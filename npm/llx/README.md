# llx

llx is a lightweight, high-performance coding agent for the terminal, ACP editors and CI. It works with any
provider and model: a ChatGPT sign-in, OpenRouter, a key for any of 200+ providers, or a model on
your own machine.

```sh
npx @localix-ai/llx --version
npm i -g @localix-ai/llx
cd your-project
llx
```

Type `/login` in the session to sign in, then ask. `llx doctor` says what is missing.

The package runs the release's own executable for macOS or Linux (glibc) on arm64 or x64. npm
installs it from the one platform package that fits (`@localix-ai/llx-<os>-<arch>`), and no
install script runs. Leaving out optional dependencies (`--omit=optional`) leaves the executable
out too. Update with `npm i -g @localix-ai/llx@latest`.

The same release installs without Node:

```sh
curl -fsSL https://llx.sh/install | sh
```

Documentation: https://cli.localix.ai · Source: https://github.com/localixai/localix-cli
