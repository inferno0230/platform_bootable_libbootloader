---
name: gbl-formatting
description: Required formatters for Rust, Python, C++, and Markdown in the GBL project.
---

# Skill: GBL Formatting

Always format code using the following tools before committing.

*   **Rust:** Use `rustfmt`.
    ```bash
    rustfmt <file>
    ```
*   **Python:** Use `pyink`.
    ```bash
    pyink <file_or_directory>
    ```
*   **C++:** Adhere to Google C++ Style. Use `clang-format`.
    ```bash
    clang-format -i <file>
    ```
*   **Markdown:** Use `prettier`.
    ```bash
    prettier --write <file>
    ```