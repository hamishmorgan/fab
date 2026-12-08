# Independent review

## Value

Each change passes its checks, and then gets a review, before it merges. The reviewer is an agent that did not make the change. The reviewer gets the change, its goal, and the charter, but not the conclusions of the maker, other than reasons in the change itself, and not the findings of earlier reviews.

Code, not the maker, starts each review and records its findings. The reviewer marks each finding that blocks: a defect that the change makes, such as an error, a contradiction, a broken charter decision, or a loss of needed meaning. A finding that only improves the change does not block. A change merges only after a review of its final version has no blocking findings, or after the owner accepts it. Each fix makes a new version, which gets a new review. If the maker does not agree with a finding, it writes its reason in the change. After five reviews with blocking findings, the change goes to the owner as blocked.

## Reason

An agent does not find its own mistakes reliably, and its report about its own work is not evidence. A reviewer that gets the conclusions of the maker, or earlier findings, tends to agree with them. Checks find the mistakes that code can find, at less cost, so they run first.

A maker that controls its own reviews stops them early. Code does not stop early, and a record that the maker does not write is evidence. A reason in the change lets a new reviewer judge a disagreement without the earlier findings.

A reviewer can nearly always find an improvement. If improvements block, reviews do not end, and the scope of the change grows. So only defects block, and other findings become new issues. Five reviews is a limit on cost, not a measured value.
