# Versioning

The rules for choosing release and development versions.

## Release versions

- They are on the `main` branch. `main` is the same as the latest release tag and only changes with a release.
- The version is chosen at release time, following common practice.
- The tag is the version with `v` in front. (e.g. `v0.2.0`)

## Development versions

- They are on the `next` branch. All development happens there.
- They end with `-dev` to tell them apart from release versions.
- Right after a release, the last number of its version goes up by one and `-dev` is added. (e.g. `0.1.0` → `0.1.1-dev`)
- The version before `-dev` does not announce the next release. Work done as `0.1.1-dev` can be released as 0.2.0.

## Setting the version for a release

1. On `next`, make a commit that changes the version to the one to release. (e.g. `0.1.1-dev` → `0.2.0`)
1. Move `main` to that commit and tag it.
1. On `next`, make a commit that changes the version back to `-dev`. (e.g. `0.2.0` → `0.2.1-dev`) Development continues from there.
