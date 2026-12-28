//! A time limit that expires while a worktree is removed must not make the
//! next cleanup fail.

use super::*;

const LIMIT: Duration = Duration::from_secs(15);

/// Creates a worktree, removes it with a check that expires after
/// `allowed_calls`, then cleans up as the next nib start does. Returns how
/// often the check was asked.
fn clean_up_after_expired_cleanup(allowed_calls: usize) -> (usize, Result<(), String>) {
    let repository = repository();
    let root = repository.path();
    let plan = Worktree::plan_preparation_authority(root, "sub-expiry").expect("plan");
    Worktree::create_from_preparation_authority(root, &plan).expect("worktree");
    let mut calls = 0;
    let _ = Worktree::cleanup_preparation_authority_with_guard(root, &plan, LIMIT, || {
        calls += 1;
        if calls > allowed_calls {
            Err("the time limit expired".to_string())
        } else {
            Ok(())
        }
    });
    forget_subagent_ownership(root, &plan.id);
    let next = Worktree::cleanup_preparation_authority_with_guard(root, &plan, LIMIT, || Ok(()))
        .map(|()| {
            assert!(!plan.path.exists(), "the worktree remains");
            let branches = git_stdout(root, &["branch", "--list", &plan.branch]);
            assert!(branches.is_empty(), "the branch remains: {branches}");
        });
    (calls, next)
}

#[test]
fn an_expired_worktree_cleanup_can_be_repeated() {
    let (calls, unlimited) = clean_up_after_expired_cleanup(usize::MAX);
    unlimited.expect("cleanup without expiry");
    let mut blocked = Vec::new();
    // The last part removes the branch and completes the ownership proof.
    for allowed_calls in calls - 12..calls {
        if let (_, Err(error)) = clean_up_after_expired_cleanup(allowed_calls) {
            blocked.push(format!("call {}: {error}", allowed_calls + 1));
        }
    }
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}
