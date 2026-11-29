#[cfg(feature = "python")]
use pyo3::prelude::*;
#[cfg(feature = "python")]
use pyo3::types::PyDict;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DublinCore {
    pub title: Option<String>,

    pub creator: Option<String>,

    pub subject: Option<Vec<String>>,

    pub description: Option<String>,

    pub publisher: Option<String>,

    pub contributor: Option<Vec<String>>,

    pub date: Option<String>,

    pub type_: Option<String>,

    pub format: Option<String>,

    pub identifier: Option<String>,

    pub source: Option<String>,

    pub language: Option<String>,

    pub relation: Option<String>,

    pub coverage: Option<String>,

    pub rights: Option<String>,
}

// Python conversion implementations
#[cfg(feature = "python")]
impl DublinCore {
    pub fn to_py_dict(&self, py: Python) -> Py<PyDict> {
        let dict = PyDict::new_bound(py);

        if let Some(ref v) = self.title {
            dict.set_item("title", v).unwrap();
        }
        if let Some(ref v) = self.creator {
            dict.set_item("creator", v).unwrap();
        }
        if let Some(ref v) = self.subject {
            dict.set_item("subject", v.clone()).unwrap();
        }
        if let Some(ref v) = self.description {
            dict.set_item("description", v).unwrap();
        }
        if let Some(ref v) = self.publisher {
            dict.set_item("publisher", v).unwrap();
        }
        if let Some(ref v) = self.contributor {
            dict.set_item("contributor", v.clone()).unwrap();
        }
        if let Some(ref v) = self.date {
            dict.set_item("date", v).unwrap();
        }
        if let Some(ref v) = self.type_ {
            dict.set_item("type", v).unwrap();
        }
        if let Some(ref v) = self.format {
            dict.set_item("format", v).unwrap();
        }
        if let Some(ref v) = self.identifier {
            dict.set_item("identifier", v).unwrap();
        }
        if let Some(ref v) = self.source {
            dict.set_item("source", v).unwrap();
        }
        if let Some(ref v) = self.language {
            dict.set_item("language", v).unwrap();
        }
        if let Some(ref v) = self.relation {
            dict.set_item("relation", v).unwrap();
        }
        if let Some(ref v) = self.coverage {
            dict.set_item("coverage", v).unwrap();
        }
        if let Some(ref v) = self.rights {
            dict.set_item("rights", v).unwrap();
        }

        dict.unbind()
    }
}
