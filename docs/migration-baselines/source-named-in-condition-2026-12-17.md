# The source named in a condition, and a pronoun after it (2026-12-17)

Production QA (engine a2be6e3 vs main): Ajani, Nacatl Avenger's 0 ability
`When you do, if you control a red permanent other than Ajani, he deals
damage ...` was read in a2be6e3 by a legacy recognizer. Main refused it in
three places:

1. The controlled-permanent presence condition did not take the
   postnominal source exclusion `other than NAME` (CR 109.5, 201.5). It now
   reads it as it reads `another`; both together are refused.
2. The reflexive `When you do, if ...` guard was read without the ability's
   name links, so `Ajani` did not name the source. The guard now reads with
   the enclosing ability's name links.
3. A gendered pronoun after an action kept its diagnostic, because the source
   may be a new object (CR 400.7). When the pronoun's own sentence named the
   source again before it, the pronoun co-refers with that mention and names
   the source. Without a new mention it stays refused.

The IR is the same as the existing `another` and source forms, so no runtime
code changed.

## Evidence

- Fixture `references/source-named-in-condition`: exact two-face Ajani (it
  also needs the coordinated head choice, so this branch is stacked on it), an
  upkeep sibling, a reflexive sibling with `she`, a near-miss with both
  `another` and `other than NAME`, and a near-miss pronoun without a new
  mention.
