# Cost

## Value

Agents run on flat-price subscriptions, through the official command-line tools of each provider. Pay-per-use is a capped overflow only. The fab never passes a subscription token through a proxy. A subscription costs the same whether the fab uses it or not, so the fab uses it fully: it reaches each usage limit of a subscription shortly before that limit resets, and not long before. The fab measures its cost for each merged change.

## Reason

A factory can spend hundreds of dollars a day at pay-per-use prices, which a personal budget cannot pay. Usage of a subscription that is not used before a reset is lost, and a limit that is reached long before its reset stops all work until then. Providers forbid the use of subscription tokens through proxies. A cost that is not measured cannot be reduced.
