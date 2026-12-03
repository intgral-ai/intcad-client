use serde_json::json;
use solidcraft_engine::Session;

mod save_reopen;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    match (args.next(), args.next()) {
        (None, _) => smoke(),
        (Some(flag), None) if flag == "--self-test-save-reopen" => {
            save_reopen::run()?;
            println!("{}", save_reopen::SUCCESS_RECORD);
            Ok(())
        }
        (Some(flag), _) => Err(format!("unknown argument `{flag}`; the only mode is --self-test-save-reopen").into()),
    }
}

/// The original default smoke, unchanged: one box, save, reopen, compare feature count.
fn smoke() -> Result<(), Box<dyn std::error::Error>> {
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
    println!("client diagnostic ok: features={features} bytes={}", std::fs::metadata(&path)?.len());
    std::fs::remove_dir_all(&dir).ok();
    Ok(())
}
