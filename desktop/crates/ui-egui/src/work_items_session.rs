//! One assistant conversation bound to one desktop window (`WindowWork`): the window's
//! identity context, the conversation's goal, session generations, and the lease that lets
//! admitted work keep the actor and paths it started with. Only native code can rebind the
//! active copy; a page message or a tool parameter can never name a different window.

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

    struct Fixture {
        root: PathBuf,
        design: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn project(label: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!(
            "intcad-window-work-{label}-{}-{}",
            std::process::id(),
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(&root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        git(&["init", "-qb", "main"]);
        git(&["config", "user.name", "Window Work Test"]);
        git(&["config", "user.email", "window-work@example.invalid"]);
        let design = root.join("Box.sc");
        std::fs::write(&design, b"window work test design\n").unwrap();
        intcad_project::project::attach(&design).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "baseline"]);
        Fixture { root, design }
    }

    struct Worktree {
        directory: PathBuf,
        main: PathBuf,
    }

    impl Drop for Worktree {
        fn drop(&mut self) {
            let _ = std::process::Command::new("git")
                .current_dir(&self.main)
                .args(["worktree", "remove", "--force", self.directory.to_str().unwrap()])
                .output();
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    fn contribution_copy(fixture: &Fixture, label: &str) -> (Worktree, ActiveCopy) {
        let directory = fixture.root.parent().unwrap().join(format!(
            "intcad-window-work-copy-{label}-{}-{}",
            std::process::id(),
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        let branch = format!("work/g01/{}", intcad_project::work_items::format::new_id());
        let output = std::process::Command::new("git")
            .current_dir(&fixture.root)
            .args(["worktree", "add", "-q", "-b", &branch, directory.to_str().unwrap(), "main"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git worktree add: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let copy = ActiveCopy::confirmed(directory.clone(), Some(branch));
        (Worktree { directory, main: fixture.root.clone() }, copy)
    }

    fn identity(
        project: &Path,
        copy_root: &Path,
        branch: Option<&str>,
        account: Option<&str>,
    ) -> Identity {
        Identity {
            enabled: true,
            project: Some(project.to_path_buf()),
            copy: Some(ActiveCopy::confirmed(copy_root.to_path_buf(), branch.map(str::to_owned))),
            account: account.map(str::to_owned),
            agent: None,
        }
    }

    fn context_of(work: &WindowWork, identity: Identity) -> WindowContext {
        WindowContext::new(work.window, work.generation, identity)
    }

    #[test]
    fn window_work_one_session_and_its_lease() {
        let fixture = project("one-session");
        let mut work = WindowWork::default();
        let live = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")));
        let binding = work.bind(live.clone(), "g01".into()).unwrap();
        let lease = work.admit(&binding, &live).unwrap();
        assert_eq!(lease.goal(), "g01");
        assert_eq!(lease.actor().account, "alice");
        assert_eq!(lease.project(), fixture.root.as_path());
        assert_eq!(lease.copy(), fixture.root.as_path());
        assert_eq!(lease.branch(), Some("main"));
        assert_eq!(lease.session(), 1);

        let second = work.bind(live, "g02".into());
        assert!(second.is_err(), "a second session in one window is refused");
        assert_eq!(second.unwrap_err(), BindError::SessionActive);

        work.end(&binding).unwrap();
        assert_eq!(work.admit(&binding, &context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")))).unwrap_err(), BindError::GoalEnded);
        assert_eq!(lease.goal(), "g01", "an issued lease carries its own work");
        assert_eq!(lease.actor().account, "alice", "an issued lease keeps its actor");

        let next = work.bind(context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice"))), "g02".into()).unwrap();
        assert_eq!(next.session(), 2);
        assert_eq!(
            work.admit(&binding, &context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")))).unwrap_err(),
            BindError::UnknownSession
        );
        assert!(work.admit(&next, &context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")))).is_ok());
    }

    #[test]
    fn window_work_reports_what_changed_before_approval() {
        let fixture = project("changed");
        let other = project("changed-other");
        let mut work = WindowWork::default();
        let live = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")));
        let binding = work.bind(live.clone(), "g01".into()).unwrap();

        let signed_out = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), None));
        assert_eq!(work.admit(&binding, &signed_out).unwrap_err(), BindError::SignedOut);
        let other_account = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("bob")));
        assert_eq!(work.admit(&binding, &other_account).unwrap_err(), BindError::AccountChanged);
        let mut agent = identity(&fixture.root, &fixture.root, Some("main"), Some("alice"));
        agent.agent = Some("claude".into());
        assert_eq!(work.admit(&binding, &context_of(&work, agent)).unwrap_err(), BindError::AgentChanged);
        let other_project = context_of(&work, identity(&other.root, &other.root, Some("main"), Some("alice")));
        assert_eq!(work.admit(&binding, &other_project).unwrap_err(), BindError::ProjectChanged);
        let other_copy = context_of(&work, identity(&fixture.root, &fixture.root, Some("work/alternate"), Some("alice")));
        assert_eq!(work.admit(&binding, &other_copy).unwrap_err(), BindError::CopyChanged);
        let mut off = identity(&fixture.root, &fixture.root, Some("main"), Some("alice"));
        off.enabled = false;
        assert_eq!(work.admit(&binding, &context_of(&work, off)).unwrap_err(), BindError::TicketsOff);

        // Same identity fields, one generation later: a change and return is still stale.
        let same = identity(&fixture.root, &fixture.root, Some("main"), Some("alice"));
        let returned = WindowContext::new(work.window, work.generation + 1, same.clone());
        assert_eq!(work.admit(&binding, &returned).unwrap_err(), BindError::ContextChanged);
        // A fresh window with the same account, project and copy is a different window.
        let restarted = WindowContext::new(work.window + 1, work.generation, same);
        assert_eq!(work.admit(&binding, &restarted).unwrap_err(), BindError::WrongWindow);

        work.end(&binding).unwrap();
        assert_eq!(work.admit(&binding, &live).unwrap_err(), BindError::GoalEnded);
        assert_eq!(work.bind(live, "".into()).unwrap_err(), BindError::InvalidGoal);
    }

    #[test]
    fn window_work_rebinds_only_the_active_copy() {
        let fixture = project("rebind");
        let (_worktree, copy) = contribution_copy(&fixture, "rebind");
        let mut work = WindowWork::default();
        let live = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")));
        let binding = work.bind(live, "g01".into()).unwrap();
        let rebound = work.rebind_to_copy(&binding, copy.clone()).unwrap();
        assert_eq!(rebound.goal(), "g01");
        assert_eq!(rebound.session(), binding.session());
        assert_eq!(rebound.project(), Some(fixture.root.as_path()), "a contribution copy keeps its project");
        assert_eq!(rebound.copy().unwrap().root(), copy.root());

        let after = context_of(&work, identity(&fixture.root, copy.root(), copy.branch(), Some("alice")));
        assert!(work.admit(&rebound, &after).is_ok());
        assert_eq!(work.admit(&binding, &after).unwrap_err(), BindError::CopyChanged);

        let foreign = Binding { window: work.window + 1, ..binding.clone() };
        assert_eq!(work.rebind_to_copy(&foreign, copy.clone()).unwrap_err(), BindError::WrongWindow);
        let ended = Binding { session: binding.session() + 1, ..binding.clone() };
        assert_eq!(work.rebind_to_copy(&ended, copy.clone()).unwrap_err(), BindError::UnknownSession);
        let bad = ActiveCopy::confirmed(PathBuf::from("/no-such-project"), Some("main".into()));
        assert_eq!(work.rebind_to_copy(&rebound, bad).unwrap_err(), BindError::InvalidCopy);
    }
}
