import re

def rewrite(path, changes):
    with open(path, "r") as f:
        content = f.read()
    for old, new in changes:
        content = content.replace(old, new)
    with open(path, "w") as f:
        f.write(content)

rewrite("repo-rules/src/timing_budget_tests.rs", [
    ("""
fn verify_absolute_budgets_are_not_added() {
""", """
fn verify_absolute_budgets_are_not_added() {
""")
])

