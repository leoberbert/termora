<div align="center">

<img src="res/icons/hicolor/256x256/apps/io.github.leoberbert.Termora.svg" alt="Termora" width="180">

# Termora

### Seu terminal, reimaginado.
**O terminal Linux para quem vive conectado em muitos servidores.**

[![Rust Checks](https://github.com/leoberbert/termora/actions/workflows/rust-checks.yml/badge.svg)](https://github.com/leoberbert/termora/actions/workflows/rust-checks.yml)
![Rust](https://img.shields.io/badge/Rust-2024-FF454E?logo=rust&logoColor=white&labelColor=11151D)
![Wayland](https://img.shields.io/badge/Wayland%20%7C%20X11-native-A4AFBF?labelColor=11151D)
![Linux](https://img.shields.io/badge/Linux-only-A4AFBF?logo=linux&logoColor=white&labelColor=11151D)
![License](https://img.shields.io/badge/License-GPL--3.0--only-76E4D0?labelColor=11151D)

<sub>OpenSSH do sistema · Senhas só no chaveiro · Sem conta · Sem telemetria · Sem Electron</sub>

</div>

---

Dezenas de servidores, um terminal por janela, senhas num arquivo de texto e um broadcast que manda o comando para onde não devia. O Termora junta tudo num lugar só, sem abrir mão da segurança.

**Termora** organiza suas sessões SSH em pastas, abre um gerenciador de arquivos SFTP por aba, cuida dos túneis e faz broadcast com revisão. A conexão é sempre do OpenSSH instalado: `known_hosts`, agente e `~/.ssh/config` continuam sob seu controle.

> [!NOTE]
> **v1.0.0-rc.1, candidata à 1.0.** Pacote Arch/CachyOS homologado; Flatpak, `.deb` e `.rpm` são gerados pelo workflow de release. Pendências da versão estável no [roadmap](ROADMAP.md).

## Destaques

|  |  |
| --- | --- |
| 🗂️ **Sessões organizadas** | Pastas e subpastas, favoritos, recentes, tags e pesquisa instantânea. Uma pasta abre todas as suas sessões de uma vez. |
| 🔐 **SSH de verdade** | Usa o cliente OpenSSH do sistema. Host keys, agente, jump hosts e `~/.ssh/config` continuam com ele. |
| 🔑 **Senhas no chaveiro** | Segredos só no Secret Service do sistema, nunca no banco, em argv ou em log. |
| 📁 **SFTP por aba** | Gerenciador de arquivos sob o terminal: navegar, renomear, permissões, upload, download, fila e cancelamento. |
| 🚇 **Túneis `-L` `-R` `-D`** | Por sessão, com prontidão confirmada pelo OpenSSH, loopback por padrão e aviso quando expostos à rede. |
| 📡 **Broadcast com revisão** | Um comando para vários terminais, SSH ou locais: só recebe quem está marcado. Envios para servidores pedem confirmação, que pode ser lembrada; com produção, ela aparece sempre. |
| 📥 **Importação** | `~/.ssh/config`, Zash Terminal e SecureCRT, sempre numa pasta nova e sem senhas. |
| 📊 **Status do host** | CPU, memória, disco e distribuição do computador da aba ativa: este, ou o servidor, pela própria conexão. |
| 📝 **Comandos e registro** | Comandos salvos, histórico opcional de envios, workspaces, terminal SFTP e log da sessão em arquivo. |
| 🎨 **Temas** | 32 temas: Graphite, Obsidian, Nordic, Carbon, Paper e outros 27, como Dracula, Nord, Catppuccin, Gruvbox, Solarized e Tokyo Night, com densidade ajustável e esquemas de cores próprios do terminal. |

## Uso

| Atalho | Ação |
| --- | --- |
| `Ctrl+Shift+B` | Mostrar ou ocultar o painel de sessões |
| `Ctrl+Shift+Y` | Abrir o broadcast |
| `Ctrl+Enter` | Enviar o comando do broadcast |
| `F2` | Renomear a sessão selecionada na árvore |

Uma sessão abre em nova aba. Na barra de atividades estão Sessões, Arquivos, Túneis, Workspaces, Histórico, Comandos salvos, Importar/exportar e Configurações.

### Produção

Marque uma sessão ou pasta como produção (tag ou nome com `prod`) e o Termora passa a protegê-la:

| Situação | O que acontece |
| --- | --- |
| Broadcast com destino de produção | Confirmação a cada envio, com o texto e a lista exata de destinos |
| Colar mais de uma linha | Confirmação antes de enviar |
| Abas e árvore | Prefixo `PROD ·` e marcador visível, sem depender só de cor |

> [!WARNING]
> No broadcast, "Enfileirado" quer dizer aceito pela fila de entrada do terminal, não executado. Confira o resultado em cada servidor.

<details>
<summary><b>Onde ficam os dados</b></summary>

| Item | Local |
| --- | --- |
| Sessões, histórico e comandos salvos | `~/.local/share/io.github.leoberbert.Termora/sessions.db` (SQLite, 0600) |
| Senhas e passphrases | Chaveiro do sistema (Secret Service) |
| Exportações e backups | JSON sem segredos, permissão 0600 |

O Termora não lê nem altera os dados do COSMIC Terminal; os dois podem rodar ao mesmo tempo.

</details>

## Gerenciador de arquivos SFTP

Cada aba SSH tem seu próprio gerenciador de arquivos, num painel sob o terminal, usando o `sftp` do OpenSSH.

| Recurso | Detalhes |
| --- | --- |
| 🗂️ **Navegação** | Tabela com colunas que se ajustam à largura, ordenação, filtro e arquivos ocultos |
| ✏️ **Operações** | Nova pasta, renomear, permissões e exclusão com confirmação |
| ⬆️ **Envio** | Pelo seletor de arquivos, sem sobrescrever o que já existe |
| ⬇️ **Download** | Para `~/Downloads`, com progresso e cancelamento |
| 📋 **Transferências** | Fila configurável (1 a 4 simultâneas) numa aba própria |
| 🪟 **Painel** | Maximizar, recolher e redimensionar pela alça |

Um erro de operação, como caminho inexistente ou falta de permissão, aparece só no aviso e não derruba a conexão. Nada passa por shell: o SFTP usa `sftp -b` com caminhos entre aspas, numa conexão de controle própria.

## Compatibilidade

| Formato | Status |
| --- | --- |
| **Arch / CachyOS** | ✅ `PKGBUILD` homologado em contêiner limpo e exercitado em Wayland (niri) |
| **Flatpak** | ✅ Testado em CachyOS, Fedora 45 e Ubuntu 26.04; shells, `ssh` e `sftp` rodam no host. Limites em [empacotamento](docs/PACKAGING.md#flatpak) |
| **Debian 13+ / Ubuntu 24.04+** | ⚠️ `.deb` gerado pelo workflow |
| **Fedora** | ⚠️ `.rpm` gerado pelo workflow |
| **Binário portátil** (x86_64, aarch64) | ⚠️ `.tar.gz` gerado pelo workflow, glibc 2.39+ |
| AUR / Flathub | 🚧 planejado, ainda não publicado |
| macOS / Windows | ❌ fora do escopo |

Wayland e X11 são suportados. Leitor de tela ainda não funciona, porque a libcosmic não expõe a árvore de acessibilidade ([validação](docs/validation/05-release-validation.md)).

## Como a senha chega ao SSH

```mermaid
flowchart LR
    A[Abrir sessão] --> B[ssh do sistema no PTY]
    B --> C{Pede senha?}
    C -- não --> G[Conectado]
    C -- sim --> D[askpass do Termora]
    D --> E{Token de uso único e uid conferem?}
    E -- não --> X[Recusa]
    E -- sim --> F[Lê o chaveiro e entrega uma vez]
    F --> G
```

A senha nunca passa por argv, banco ou log. Chave de host desconhecida pede confirmação; chave alterada é recusada sem tocar no `known_hosts`. Modelo completo e limites: [docs/SECURITY.md](docs/SECURITY.md).

## Instalação

```bash
git clone https://github.com/leoberbert/termora
cd termora
just build-release
sudo just install
```

Requer Linux e Rust **1.93+**. Dependências de sistema, pacotes `.deb`, `.rpm`, Arch e Flatpak: **[docs/PACKAGING.md](docs/PACKAGING.md)**. Para rodar sem instalar: `cargo run --locked --release -- --no-daemon`.

## Desenvolvimento

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets --all-features
```

Os testes de SSH, túneis e SFTP usam um `sshd` local sem privilégios, nunca `~/.ssh`, o chaveiro pessoal ou servidores reais. Leia [AGENTS.md](AGENTS.md), a [arquitetura](docs/ARCHITECTURE.md), o [guia de desenvolvimento](docs/DEVELOPMENT.md) e o [roadmap](ROADMAP.md) antes de contribuir.

<details>
<summary><b>Documentação</b></summary>

- [Matriz de funcionalidades](docs/FEATURE_MATRIX.md) e [plano de sessões](docs/SESSIONS.md)
- [Direção visual](docs/DESIGN_SYSTEM.md) e [desempenho](docs/PERFORMANCE.md)
- [Decisões de arquitetura](docs/adr/) e [mudanças](CHANGELOG.md)

</details>

## Créditos

O Termora é baseado no **COSMIC Terminal** e mantém dele o motor do terminal, as abas e as divisões. A emulação vem do [alacritty\_terminal](https://docs.rs/alacritty_terminal), do projeto [Alacritty](https://github.com/alacritty/alacritty), com renderização bidirecional e ligaduras via `cosmic-text`. O recurso `wgpu`, ativo por padrão, usa a GPU com `glyphon` e `wgpu`; se não estiver disponível, a renderização cai para `softbuffer` e `tiny-skia`. Histórico e atribuições: [docs/UPSTREAM.md](docs/UPSTREAM.md).

Esquemas de cores podem ser importados em `Exibir → Esquemas de cores...`; há modelos na pasta [color-schemes](color-schemes).

---

<div align="center">

GPL-3.0-only · Feito por [Leonardo Berbert](https://github.com/leoberbert)

</div>
