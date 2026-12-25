# Contributing to Hoplet

Thanks for helping make Hoplet better. Bug reports, fixes, docs and ideas are all welcome.

**Found a security problem?** Please don't open a public issue. [Report it privately](SECURITY.md).

## 1. Find or open an issue

[Search the existing issues](https://github.com/hoplet-org/hoplet/issues) first.

- **Already there?** Add any details that are missing, or comment that you'd like to work on it.
- **Not there?** [Open a new issue](https://github.com/hoplet-org/hoplet/issues/new/choose) and describe what happened, or what you'd like to change.
- **Just a question?** Ask in [Discussions](https://github.com/hoplet-org/hoplet/discussions).

For anything bigger than a small fix, wait for a reply before you start, so you don't spend time on something we can't merge. Typos and small docs fixes don't need an issue.

New here? Look for issues labelled [good first issue](https://github.com/hoplet-org/hoplet/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22).

## 2. Fork the repository and create a branch

[Fork Hoplet](https://github.com/hoplet-org/hoplet/fork), then clone your fork and branch from `main`:

```sh
git clone https://github.com/<your-username>/hoplet.git
cd hoplet
git switch -c fix/preview-cleanup
```

Give the branch a short name that says what it does, such as `fix/preview-cleanup` or `docs/backup-guide`.

## 3. Make your change

- Keep it to one fix or feature. Two small pull requests are easier to review than one big one.
- Add a test when you change how something behaves.
- Update the docs when people will notice the difference.
- Never commit passwords, tokens or `.env` files.

The [development guide](docs/development.md) explains how to build, run and test Hoplet.

## 4. Sign your commits

**We only accept signed commits.** A signature shows that a commit really came from you. GitHub marks signed commits as **Verified**.

If you already use an SSH key with GitHub, you can sign with it:

```sh
git config --global gpg.format ssh
git config --global user.signingkey ~/.ssh/id_ed25519.pub
git config --global commit.gpgsign true
```

Then [add the same key to GitHub](https://github.com/settings/ssh/new) again, this time with **Signing Key** as the key type. You can also [sign with GPG](https://docs.github.com/en/authentication/managing-commit-signature-verification).

<details>
<summary>Already made commits without signing them?</summary>

Sign every commit on your branch, then update your fork:

```sh
git fetch https://github.com/hoplet-org/hoplet.git main
git rebase --exec 'git commit --amend --no-edit -S' FETCH_HEAD
git push --force-with-lease
```

</details>

Start each commit message with a verb and say what it does: `Fix preview cleanup after a failed build`.

## 5. Open a pull request

Push your branch and [open a pull request](https://github.com/hoplet-org/hoplet/compare) against `main`. In the description:

- Link the issue, for example `Closes #123`.
- Say what changed and why.
- Say how you tested it. Add a screenshot if the change is visible.

Automatic checks run on every pull request. If one fails, push a fix to the same branch.

## 6. Review

A maintainer will review your pull request and may ask for changes. Push them to the same branch and the pull request updates itself. Once it's approved and the checks pass, we'll merge it.

## License

Hoplet uses the [Apache License 2.0](LICENSE). By opening a pull request, you agree to share your contribution under the same license.
