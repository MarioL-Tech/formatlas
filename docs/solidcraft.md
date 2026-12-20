# Experimental SolidCraft previews

Formatlas displays the **last cached solid**, not a recomputation of the
design. It never runs project commands, plugins or the SolidCraft CLI.
Plain JSON, drawings, multiple final bodies, linked designs and missing
or stale caches are unsupported. If a file is refused, resave it in
SolidCraft with its model cache or export STEP.

The [offline conversion helper](../README.md#linux-without-nix) checks
the SolidCore version 10 cache manifest. cadmpeg 0.7.11 checks the document
and payload hashes. The preview requires matching topology counts and a
valid Open Cascade solid. No measurements are taken from the conversion.

| Producer | Document | Verified examples |
| --- | --- | --- |
| SolidCraft 0.44.1 | 57 | One cached 20 × 10 × 5 mm part with a cut and fillet |
| SolidCraft 0.61.0 | 88 | A 40 × 20 × 10 mm box and a second version with a 6 mm through-hole |

cadmpeg 0.7.11 reports version 88 as unclassified, not a fully supported
document dialect. Only the tested 0.61.0 cache combination is accepted
for this version, with no pending format changes. The test geometry was
created from scratch using the [upstream CLI](https://github.com/tangency-labs/solidcraft/tree/v0.61.0)
(MIT or Apache-2.0). Changing the document without updating its cache,
damaging the cached payload, or removing the cache all produced refusals.
