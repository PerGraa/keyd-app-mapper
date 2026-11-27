use std::process::Command;

pub fn apply_bindings(bindings: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let keyd_bin = std::env::var("KEYD_BIN").unwrap_or_else(|_| "keyd".to_string());
    
    let mut cmd = Command::new(&keyd_bin);
    cmd.arg("bind").arg("reset");
    cmd.args(bindings);
    
    let output = cmd.output()?;
    
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!("keyd bind failed: {}", stderr);
    }
    
    Ok(())
}
