//! Slots and aliases from llama.cpp's models.ini (router presets): the queue never sends a model more requests than it has slots.

use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Models {
    names: HashMap<String, String>,
    slots: HashMap<String, u32>,
}

impl Models {
    pub fn parse(text: &str) -> Models {
        let mut default_slots = 1;
        let mut sections: Vec<(String, Option<u32>, Vec<String>)> = vec![];
        let mut section: Option<String> = None;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let name = name.trim().to_string();
                if name != "*" {
                    sections.push((name.clone(), None, vec![]));
                }
                section = Some(name);
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match (section.as_deref(), k) {
                (Some("*"), "parallel") => default_slots = v.parse().unwrap_or(1),
                (Some(_), "parallel") => {
                    if let Some(s) = sections.last_mut() {
                        s.1 = v.parse().ok();
                    }
                }
                (Some(_), "alias") => {
                    if let Some(s) = sections.last_mut() {
                        s.2.extend(v.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()));
                    }
                }
                _ => {}
            }
        }
        let mut m = Models::default();
        for (name, slots, aliases) in sections {
            m.slots.insert(name.clone(), slots.unwrap_or(default_slots).max(1));
            for a in aliases {
                m.names.insert(a, name.clone());
            }
            m.names.insert(name.clone(), name);
        }
        m
    }

    /// The router instance serving this model id (an alias shares its model's slots).
    pub fn instance(&self, id: &str) -> Option<&str> {
        self.names.get(id).map(String::as_str)
    }

    pub fn slots(&self) -> &HashMap<String, u32> {
        &self.slots
    }
}
