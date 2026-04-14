---
name: gbl-contribution
description: Directives for branching, commit message formatting, and Gerrit submissions in the GBL monorepo.
---

# Skill: GBL Contribution

Follow these standard Android Open Source Project (AOSP) practices for all contributions.

## 1. Workflow
*   **Branching:** Use the `repo` tool.
*   **Code Review:** Submit via Gerrit using `repo upload`.

## 2. Commit Messages
All commit messages must strictly adhere to the Android convention.
*   A `Bug:` tag is **mandatory**.
*   A `Test:` tag is optional.

**Format Example:**
```text
gbl: Resolve boot failure on device XYZ

This change addresses a null pointer dereference in the EFI
protocol handling, which caused a boot hang.

Bug: b/123456789
```