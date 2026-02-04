use super::*;

pub(crate) struct Workspace {
  documents: HashMap<lsp::Url, Document>,
}

impl Workspace {
  pub(crate) fn new() -> Self {
    Self {
      documents: HashMap::new(),
    }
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
}
