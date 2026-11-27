use std::fs;
use glob::Pattern;

pub struct AppBinding {
    pub class_pattern: Pattern,
    pub title_pattern: Pattern,
    pub bindings: Vec<String>,
}

pub struct Config {
    bindings: Vec<AppBinding>,
    config_path: String,
    last_mtime: u64,
}

pub fn normalize_class(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

pub fn normalize_title(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

impl Config {
    pub fn new(config_path: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let mut config = Config {
            bindings: Vec::new(),
            config_path: config_path.to_string(),
            last_mtime: 0,
        };
        config.reload()?;
        Ok(config)
    }

    pub fn reload(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let metadata = fs::metadata(&self.config_path)?;
        let mtime = metadata.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs();
        
        if mtime == self.last_mtime {
            return Ok(());
        }

        self.last_mtime = mtime;
        let content = fs::read_to_string(&self.config_path)?;
        self.bindings = Self::parse_config(&content)?;
        Ok(())
    }

    fn parse_config(content: &str) -> Result<Vec<AppBinding>, Box<dyn std::error::Error>> {
        let mut bindings = Vec::new();
        let mut current_class_pattern: Option<String> = None;
        let mut current_title_pattern: Option<String> = None;
        let mut current_bindings: Vec<String> = Vec::new();

        for line in content.lines() {
            let line = line.trim();
            
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if line.starts_with('[') && line.ends_with(']') {
                // Save previous section if any
                if let (Some(class), title) = (current_class_pattern.take(), current_title_pattern.take()) {
                    if !current_bindings.is_empty() {
                        bindings.push(AppBinding {
                            class_pattern: Pattern::new(&class)?,
                            title_pattern: Pattern::new(&title.unwrap_or_else(|| "*".to_string()))?,
                            bindings: current_bindings.clone(),
                        });
                    }
                    current_bindings.clear();
                }

                // Parse new section
                let section = &line[1..line.len()-1];
                let parts: Vec<&str> = section.split('|').collect();
                current_class_pattern = Some(parts[0].to_string());
                current_title_pattern = if parts.len() > 1 {
                    Some(parts[1].to_string())
                } else {
                    Some("*".to_string())
                };
            } else if let (Some(_), Some(_)) = (&current_class_pattern, &current_title_pattern) {
                // Binding line
                current_bindings.push(line.to_string());
            }
        }

        // Save last section
        if let (Some(class), title) = (current_class_pattern, current_title_pattern) {
            if !current_bindings.is_empty() {
                bindings.push(AppBinding {
                    class_pattern: Pattern::new(&class)?,
                    title_pattern: Pattern::new(&title.unwrap_or_else(|| "*".to_string()))?,
                    bindings: current_bindings,
                });
            }
        }

        Ok(bindings)
    }

    pub fn lookup_bindings(&self, class: &str, title: &str) -> Vec<&str> {
        let norm_class = normalize_class(class);
        let norm_title = normalize_title(title);
        
        let mut result = Vec::new();
        for binding in &self.bindings {
            if binding.class_pattern.matches(&norm_class) && 
               binding.title_pattern.matches(&norm_title) {
                result.extend(binding.bindings.iter().map(|s| s.as_str()));
            }
        }
        result
    }

    pub fn check_and_reload(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        let metadata = fs::metadata(&self.config_path)?;
        let mtime = metadata.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs();
        
        if mtime != self.last_mtime {
            self.reload()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}






