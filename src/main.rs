use serde_json::json;
use solidcraft_engine::Session;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("intcad-client-diag-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("diag.sc");
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": 10, "width": 10, "height": 10}))?;
    let features = session.doc.features.len();
    session.execute("file.save", &json!({"path": path}))?;
    let mut reopened = Session::default();
    reopened.execute("doc.open", &json!({"path": path}))?;
    if reopened.doc.features.len() != features {
        return Err(format!("feature count changed: {features} -> {}", reopened.doc.features.len()).into());
    }
    println!(
        "client diagnostic ok: features={features} bytes={}",
        std::fs::metadata(&path)?.len()
    );
    std::fs::remove_dir_all(&dir).ok();
    Ok(())
}
