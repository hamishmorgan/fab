# Building blocks

## Value

Use stable, established tools for the hard parts, such as version control, CI, sandboxes, storage, and cryptography. Write the layer above them as small custom code that fits the fab. Before a component is written, name the established tool that could replace it, and say why it does not.

## Reason

Agents make custom glue cheap to write. The cost is in edge cases that mature tools already handle. A large framework brings more than the fab needs, and its rules change.
