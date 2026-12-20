import {
  id = "jura"
  to = github_repository.this
}
resource "github_repository" "this" {
  # Only the squash title and message are set: GitHub drops them for disallowed merge methods.
  allow_auto_merge            = true
  allow_merge_commit          = false
  allow_rebase_merge          = false
  allow_squash_merge          = true
  allow_update_branch         = true
  archived                    = false
  archive_on_destroy          = true
  auto_init                   = false
  delete_branch_on_merge      = true
  description                 = "A dependency manager for Amber: transitive dependencies, pinned revisions and a lockfile"
  has_discussions             = false
  has_issues                  = true
  has_projects                = false
  has_wiki                    = false
  name                        = "jura"
  squash_merge_commit_message = "PR_BODY"
  squash_merge_commit_title   = "PR_TITLE"
  topics                      = ["amber", "amber-lang", "package-manager", "rust"]
  visibility                  = "public"
  web_commit_signoff_required = false

  dynamic "security_and_analysis" {
    for_each = var.github_actions ? [] : [true]
    content {
      secret_scanning {
        status = "enabled"
      }
      secret_scanning_push_protection {
        status = "enabled"
      }
    }
  }

  lifecycle {
    ignore_changes = [
      # Cannot be imported
      archive_on_destroy,
      # Not a repository setting at all -- a deprecated provider flag about how to read one --
      # so an imported resource never carries it and every plan would show it being set.
      ignore_vulnerability_alerts_during_read,
    ]
  }
}
