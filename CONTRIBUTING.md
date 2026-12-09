# Contributions

Cassiopeia is not accepting external source-code contributions at the moment. Pull requests will be closed without merging, regardless of their quality. This policy is about the project structure, not the change or the person who submitted it.

## Why not

The same source ships in two editions: this repository under the EUPL-1.2 and a proprietary Pro edition built on top of it. SenLab d.o.o. can do that because it holds the copyright on all of the code. An external contribution arrives under the EUPL alone, with the contributor retaining copyright on their lines. Because the EUPL is copyleft, the files that contribution touched could then no longer ship in the Pro edition. Merging one pull request could therefore break the two-edition model in the code it improved.

The usual solution is a contributor licence agreement that gives the project the right to license a contribution under both editions. Cassiopeia does not have one yet, and its wording remains a legal question. Until that is settled, accepting code would either break the model or use contributed work in ways the contributor never explicitly approved. For now, code contributions remain closed.

This policy does not put any restriction on what is already here. Everything in the FOSS edition stays there permanently, and a capability released here is never moved into Pro later. See [Editions](README.md#editions).

## What is welcome

Everything that is not a code change, and all of it is genuinely useful.

**Bugs.** Open a [bug report](../../issues/new?template=bug-report.yaml). Include what you ran, what you expected, what happened instead, and the output of `cassiopeia bugreport`. A source file and mapping that reproduce the problem are worth more than a description of them. If the NGSI-LD specification or the source format's specification decides what should have happened, open a [conformance report](../../issues/new?template=conformance-report.yaml) instead.

**Features.** Open a [feature request](../../issues/new?template=feature-request.yaml) describing the problem you need solved rather than the solution you have in mind.

**Documentation.** The [documentation](docs/index.md) is part of the product. If a guide is wrong, unclear, or silent on the case you hit, say so in a [documentation correction](../../issues/new?template=documentation-correction.yaml).

## Tests against real brokers

Besides the tests `cargo test --workspace` runs, the crate [`cassiopeia-broker-suite`](crates/cassiopeia-broker-suite/README.md) runs the `cassiopeia` binary against real Orion Context Brokers of every release Cassiopeia reads, and against an NGSI-LD broker, in Docker stacks. It is excluded from the default run, which lists its scenarios as ignored and contacts no broker, and runs every week and on dispatch in the `broker-suite` workflow; its README says how to run it on your own machine, which can help when a bug report concerns how Cassiopeia reads a broker.

## Security

Never report a security vulnerability through a public issue. Follow the [Cassiopeia security policy](https://github.com/vela-tools/cassiopeia/security/policy), which takes reports privately through GitHub private vulnerability reporting and acknowledges them within two working days.
