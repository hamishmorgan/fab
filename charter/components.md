# Components

## Value

The fab is made of small components. Each component has one job, states what it does not do, and works with others through files, commands, and plain text or JSON. Components are in safe Rust, with no `unsafe`. A shell script is acceptable only as glue that starts other programs.

## Reason

A component with one job can be replaced, tested, and improved alone. Rust finds many defects at compile time, which matters when agents write most of the code.
