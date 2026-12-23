# Empacotamento

Todas as receitas partem do mesmo tarball de fontes com dependências embutidas, gerado por `just dist` (`dist/termora-VERSÃO-vendored.tar.gz`: fontes do repositório + `vendor.tar` com `.cargo/config.toml` e `vendor/`). Os builds de Debian, Fedora e Flatpak não acessam a rede depois disso; o PKGBUILD segue as diretrizes do Arch e usa `cargo fetch --locked`.

O `rust-version` do `Cargo.toml` (1.93) é mais novo que o Rust de Debian 13, Ubuntu 24.04 e Fedora; os scripts de CI instalam o Rust estável com `rustup` e por isso constroem o `.deb` com `dpkg-buildpackage -d` e o `.rpm` com `rpmbuild --nodeps`. Para entrar nos repositórios oficiais dessas distribuições será preciso o toolchain da própria distribuição alcançar essa versão.

| Formato | Receita | Script de build (CI e local) | Onde foi construído |
|---|---|---|---|
| `.deb` (Debian 13+, Ubuntu 24.04+) | `debian/` | `packaging/ci/build-deb.sh` | contêineres `debian:trixie` e `ubuntu:24.04` |
| `.rpm` (Fedora) | `packaging/fedora/termora.spec` | `packaging/ci/build-rpm.sh` | contêiner `fedora:latest` |
| Arch/AUR | `packaging/arch/PKGBUILD` | `packaging/ci/build-arch.sh` | contêiner `archlinux:latest` |
| Flatpak | `packaging/flatpak/io.github.leoberbert.Termora.yml` | `flatpak-builder` | runtime `org.freedesktop.Platform//26.08` |

Construir localmente, com Docker:

```sh
just dist
docker run --rm -v "$PWD":/src:ro -v "$PWD/out":/out -w /src debian:trixie \
  packaging/ci/build-deb.sh dist/termora-*-vendored.tar.gz /out
```

Flatpak: `flatpak-builder --user --force-clean build packaging/flatpak/io.github.leoberbert.Termora.yml` (o manifesto lê `dist/`).

## Release

`.github/workflows/release.yml` roda em tags `vX.Y.Z` (a tag precisa coincidir com a versão do `Cargo.toml`): gera o tarball, os quatro pacotes e um rascunho de release com `SHA256SUMS`. Rodar manualmente (`workflow_dispatch`) gera os artefatos sem publicar. O `.deb` da release é construído em Ubuntu 24.04 (glibc 2.39), a base mais antiga suportada.

O pacote Arch da 1.0.0-rc.1 foi homologado em contêiner `archlinux:latest` limpo com o mesmo artefato: instalação, atualização sobre uma versão anterior simulada com dados preservados, convivência com o COSMIC Terminal, abertura só com as dependências declaradas, encerramento e remoção sem sobras. O binário do pacote foi exercitado em Wayland (niri aninhado) com SSH por chave, senha no chaveiro, SFTP e saída sem processos órfãos.

Uma candidata tem a tag `v1.0.0-rc.1`; no Arch a versão vira `1.0.0rc1` (`_release` guarda a grafia da tag) e em Debian/Fedora `1.0.0~rc.1`, para que a 1.0.0 seja vista como mais nova.

Para o AUR, publicar `packaging/arch/PKGBUILD` com `sha256sums` do tarball da tag e gerar `.SRCINFO` com `makepkg --printsrcinfo`.

## Flatpak

O sandbox só tem um userland mínimo, então shells, `ssh` e `sftp` rodam no host via `flatpak-spawn --host` (`src/host.rs`); o terminal usa o shell, o `~/.ssh`, o `known_hosts` e o agente do usuário. Isso exige `--talk-name=org.freedesktop.Flatpak`, que é uma saída completa do sandbox, como em todo emulador de terminal no Flatpak.

- Variáveis (incluindo o token do broker) passam por pipe (`--env-fd`), nunca por argv.
- O processo auxiliar abre mão do terminal de controle do lado do sandbox, e o Flatpak torna o terminal o terminal de controle do processo no host (controle de jobs e `/dev/tty` funcionam). `--device=all` dá ao sandbox o devpts do host, para que `tty`, `tmux` e afins resolvam o nome do terminal.
- Os hooks do OpenSSH (conexão estabelecida e `SSH_ASKPASS`) são um script em `$XDG_RUNTIME_DIR/app/io.github.leoberbert.Termora/termora-helper` que roda `flatpak run --command=termora`; o broker fica no mesmo diretório, visível para o host e para o sandbox.

Limites no Flatpak:

- "Herdar diretório de trabalho" não acompanha o shell (o processo no host está em outro namespace de pid).
- O broker não consegue conferir que quem pede a senha guardada é filho do `ssh` (outro namespace de pid); vale só o token de uso único.
- Com senha guardada, perguntas do OpenSSH que não sejam a senha (chave de host nova, por exemplo) não podem ser respondidas pelo helper sandboxed: conecte uma vez sem senha guardada ou aceite a chave fora do app.
- Cada hook inicia uma instância do sandbox (`flatpak run`), o que atrasa a confirmação "conectado".
