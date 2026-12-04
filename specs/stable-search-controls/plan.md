# Plan

1. Reproduce the accessible control and focus behavior through the real renderer and a controlled pending adapter.
2. Make the smallest renderer change that preserves the control across unchanged observations without changing action guards or native semantics.
3. Run focused regression, renderer and type checks; seek independent review before merging.
