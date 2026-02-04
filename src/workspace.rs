use super::*;

const IGNORED_DIRS: &[&str] = &[
  ".git",
  ".hg",
  ".svn",
  "node_modules",
  "target",
  "vendor",
  ".cache",
  "__pycache__",
  ".venv",
  "venv",
  "build",
  "dist",
];

pub(crate) struct Workspace {
  discovered: bool,
  documents: HashMap<lsp::Url, Document>,
  root_folders: Vec<PathBuf>,
}

impl Workspace {
  pub(crate) fn new() -> Self {
    Self {
      discovered: false,
      documents: HashMap::new(),
      root_folders: Vec::new(),
    }
  }

  pub(crate) fn set_root_folders(&mut self, folders: Vec<PathBuf>) {
    self.root_folders = folders;
  }

  /// Get document by URL
  pub(crate) fn get(&self, url: &lsp::Url) -> Option<&Document> {
    self.documents.get(url)
  }

  /// Get mutable document by URL
  pub(crate) fn get_mut(&mut self, url: &lsp::Url) -> Option<&mut Document> {
    self.documents.get_mut(url)
  }

  /// Insert or update a document
  pub(crate) fn insert(&mut self, url: lsp::Url, document: Document) {
    self.documents.insert(url, document);
  }

  /// Remove a document
  pub(crate) fn remove(&mut self, url: &lsp::Url) -> Option<Document> {
    self.documents.remove(url)
  }

  /// Check if document exists
  #[allow(dead_code)]
  pub(crate) fn contains(&self, url: &lsp::Url) -> bool {
    self.documents.contains_key(url)
  }

  /// Get all imported variable names for a document
  pub(crate) fn imported_variable_names(&self, url: &lsp::Url) -> HashSet<String> {
    let mut visited = HashSet::new();
    let mut variables = HashSet::new();
    self.collect_imported_variables(url, &mut visited, &mut variables);
    variables
  }

  fn collect_imported_variables(
    &self,
    url: &lsp::Url,
    visited: &mut HashSet<lsp::Url>,
    variables: &mut HashSet<String>,
  ) {
    if !visited.insert(url.clone()) {
      return; // Circular import protection
    }

    let Some(doc) = self.documents.get(url) else {
      return;
    };
    let base_path = url.to_file_path().ok();

    for import in doc.imports() {
      let Some(import_url) =
        self.resolve_import_path(&import.path, base_path.as_deref())
      else {
        continue;
      };

      // Collect variables from imported document
      if let Some(imported_doc) = self.documents.get(&import_url) {
        for var in imported_doc.variables() {
          variables.insert(var.name.value.clone());
        }
      }

      // Recursively process nested imports
      self.collect_imported_variables(&import_url, visited, variables);
    }
  }

  fn resolve_import_path(
    &self,
    path: &str,
    base_path: Option<&Path>,
  ) -> Option<lsp::Url> {
    let base = base_path?.parent()?;
    let resolved = if let Some(stripped) = path.strip_prefix("~/") {
      dirs::home_dir()?.join(stripped)
    } else {
      base.join(path)
    };
    let canonical = resolved.canonicalize().ok()?;
    lsp::Url::from_file_path(canonical).ok()
  }

  /// Load a document from disk if not already loaded
  pub(crate) fn ensure_document_loaded(&mut self, url: &lsp::Url) -> Option<()> {
    if self.documents.contains_key(url) {
      return Some(());
    }
    let path = url.to_file_path().ok()?;
    let content = fs::read_to_string(&path).ok()?;
    let mut document = Document {
      content: Rope::from_str(&content),
      tree: None,
      uri: url.clone(),
      version: 0,
    };
    document.parse().ok()?;
    self.documents.insert(url.clone(), document);
    Some(())
  }

  /// Load all imports for a document recursively
  pub(crate) fn load_imports(&mut self, url: &lsp::Url) {
    let mut to_process = vec![url.clone()];
    let mut visited = HashSet::new();

    while let Some(current_url) = to_process.pop() {
      if !visited.insert(current_url.clone()) {
        continue;
      }

      self.ensure_document_loaded(&current_url);

      let Some(doc) = self.documents.get(&current_url) else {
        continue;
      };
      let base_path = current_url.to_file_path().ok();
      let imports: Vec<_> = doc.imports();

      for import in imports {
        if let Some(import_url) =
          self.resolve_import_path(&import.path, base_path.as_deref())
        {
          to_process.push(import_url);
        }
      }
    }
  }

  /// Discover all justfiles in workspace and load their imports
  pub(crate) fn discover_and_load_all(&mut self) {
    if self.discovered {
      return;
    }

    let root_folders = self.root_folders.clone();
    for root in &root_folders {
      self.discover_justfiles_in_dir(root);
    }

    self.discovered = true;
  }

  fn discover_justfiles_in_dir(&mut self, dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
      return;
    };

    for entry in entries.filter_map(|e| e.ok()) {
      let path = entry.path();

      if path.is_dir() {
        // Skip ignored directories
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
          if IGNORED_DIRS.contains(&name) {
            continue;
          }
        }
        self.discover_justfiles_in_dir(&path);
      } else if Self::is_justfile(&path) {
        if let Ok(url) = lsp::Url::from_file_path(&path) {
          self.ensure_document_loaded(&url);
          self.load_imports(&url);
        }
      }
    }
  }

  fn is_justfile(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
      return false;
    };
    let lower = name.to_lowercase();
    lower == "justfile" || lower == ".justfile"
  }

  /// Get all symbols from all loaded documents
  pub(crate) fn all_symbols(&self) -> Vec<lsp::SymbolInformation> {
    self
      .documents
      .iter()
      .flat_map(|(url, doc)| {
        let mut symbols = Vec::new();

        for recipe in doc.recipes() {
          #[allow(deprecated)]
          symbols.push(lsp::SymbolInformation {
            name: recipe.name.value.clone(),
            kind: lsp::SymbolKind::FUNCTION,
            tags: None,
            deprecated: None,
            location: lsp::Location {
              uri: url.clone(),
              range: recipe.range,
            },
            container_name: None,
          });
        }

        for variable in doc.variables() {
          #[allow(deprecated)]
          symbols.push(lsp::SymbolInformation {
            name: variable.name.value.clone(),
            kind: lsp::SymbolKind::VARIABLE,
            tags: None,
            deprecated: None,
            location: lsp::Location {
              uri: url.clone(),
              range: variable.range,
            },
            container_name: None,
          });
        }

        for alias in doc.aliases() {
          #[allow(deprecated)]
          symbols.push(lsp::SymbolInformation {
            name: alias.name.value.clone(),
            kind: lsp::SymbolKind::CONSTANT,
            tags: None,
            deprecated: None,
            location: lsp::Location {
              uri: url.clone(),
              range: alias.range,
            },
            container_name: None,
          });
        }

        for setting in doc.settings() {
          #[allow(deprecated)]
          symbols.push(lsp::SymbolInformation {
            name: setting.name.clone(),
            kind: lsp::SymbolKind::PROPERTY,
            tags: None,
            deprecated: None,
            location: lsp::Location {
              uri: url.clone(),
              range: setting.range,
            },
            container_name: None,
          });
        }

        symbols
      })
      .collect()
  }
}
