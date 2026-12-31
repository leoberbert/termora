<div align="center">

<img src="res/icons/hicolor/256x256/apps/io.github.leoberbert.Termora.svg" alt="" width="112">

# Termora

**O terminal Linux para quem administra servidores.**

SSH · SFTP · Túneis · Broadcast

[![Rust Checks](https://github.com/leoberbert/termora/actions/workflows/rust-checks.yml/badge.svg)](https://github.com/leoberbert/termora/actions/workflows/rust-checks.yml)
![Linux](https://img.shields.io/badge/Linux-Wayland%20%7C%20X11-4C566A?logo=linux&logoColor=white&labelColor=2E3440)
![Rust](https://img.shields.io/badge/Rust-1.93%2B-4C566A?logo=rust&logoColor=white&labelColor=2E3440)
[![Licença](https://img.shields.io/badge/Licen%C3%A7a-GPL--3.0--only-4C566A?labelColor=2E3440)](LICENSE)

[Instalação](#instalação) · [Recursos](#recursos) · [Segurança](#segurança) · [Todas as telas](docs/SCREENSHOTS.md) · [Documentação](#documentação)

</div>

<p align="center">
  <img src="docs/screenshots/overview.webp" alt="Janela principal do Termora: à esquerda, sessões em Favoritos, Recentes e pastas, com o selo PROD nos servidores de produção; à direita, três abas SSH e um terminal mostrando o estado do nginx." width="100%">
</p>

Organize suas conexões, gerencie arquivos remotos, abra túneis e envie comandos para vários servidores em uma única janela. O Termora é escrito em Rust e usa o OpenSSH do sistema: `known_hosts`, agente e `~/.ssh/config` continuam sob seu controle.

Sem conta. Sem telemetria. Senhas só no chaveiro do sistema.

## Instalação

No Arch e derivados, instale pelo [AUR](https://aur.archlinux.org/packages/termora): `paru -S termora` ou `yay -S termora`.

Nas demais, ou para não compilar, baixe o pacote da sua distribuição na [página de versões](https://github.com/leoberbert/termora/releases/latest) e instale na pasta em que o salvou:

| Distribuição | Comando |
| --- | --- |
| Arch / CachyOS | `sudo pacman -U ./termora-1*.pkg.tar.zst` |
| Debian 13+ / Ubuntu 24.04+ | `sudo apt install ./termora_*.deb` |
| Fedora | `sudo dnf install ./termora-*.rpm` |
| Outras, com [Flatpak e Flathub](https://flathub.org/setup) | `flatpak install --user ./termora.flatpak` |

Há também um binário portátil para x86_64 e aarch64. O `SHA256SUMS` traz a soma de cada arquivo.

### A partir do código-fonte

```bash
git clone https://github.com/leoberbert/termora
cd termora
just build-release
sudo just install
```

Requer Linux, [just](https://just.systems) e Rust **1.93+**. As dependências de sistema e as receitas de Arch, Flatpak, `.deb` e `.rpm` estão em **[docs/PACKAGING.md](docs/PACKAGING.md)**.

Para experimentar sem instalar: `cargo run --locked --release -- --no-daemon`.

## Recursos

**Sessões organizadas.** Pastas e subpastas, favoritos, recentes, tags e busca. Uma pasta abre todas as suas sessões de uma vez, e um workspace reabre o conjunto de abas que você salvou.

**Gerenciador de arquivos.** Cada aba tem o seu, sob o terminal: por SFTP numa aba SSH, deste computador num terminal local.

**Túneis SSH.** Encaminhamentos locais, remotos e dinâmicos (`-L`, `-R` e `-D`) por sessão, com aviso quando ficam expostos à rede.

**Broadcast com revisão.** Um comando para vários terminais, SSH ou locais: só recebe quem você marcar.

**Comandos, histórico e log.** Comandos salvos em pastas, histórico opcional de envios e registro da sessão em arquivo.

**Informações do host.** Distribuição, CPU, memória e disco no rodapé: deste computador ou do servidor da aba ativa, lidos pela própria conexão.

**Importação.** Traz sessões do `~/.ssh/config`, do Zashterminal e do SecureCRT, sempre para uma pasta nova. As senhas do Zashterminal e do SecureCRT são uma opção à parte e vão direto para o chaveiro; as do SecureCRT 9.3 em diante podem precisar ser digitadas de novo.

**Backup.** Um arquivo com todas as sessões e, se você quiser, as senhas delas e as do menu Senhas, cifradas com uma senha que você escolhe. Restaurar em outro computador traz tudo de volta sem digitar senha por senha.

### Arquivos remotos

<p align="center">
  <img src="docs/screenshots/sftp.webp" alt="Terminal na parte de cima e, embaixo, os arquivos remotos do servidor web-01 em uma tabela com nome, tamanho, data, permissões, proprietário e grupo." width="840">
</p>

Navegue, filtre, renomeie, mude permissões, envie e baixe sem sair do terminal. As transferências entram em uma fila com progresso e cancelamento, e um envio não sobrescreve o que já existe. Um erro de operação, como falta de permissão, aparece como aviso e não derruba a conexão.

### Broadcast e produção

<p align="center">
  <img src="docs/screenshots/broadcast.webp" alt="Diálogo “Enviar comando para produção?” com o comando uptime e a lista de destinos, api-01 e web-01, antes de confirmar o envio." width="840">
</p>

Marque uma sessão ou pasta como produção, com a tag ou o nome contendo `prod`, para ter confirmações adicionais:

- **Broadcast:** confirmação a cada envio, com o comando e a lista exata de destinos.
- **Colar mais de uma linha:** confirmação antes de enviar.
- **Abas e árvore:** o marcador `PROD` identifica a sessão, sem depender só de cor.

> [!WARNING]
> No broadcast, "Enfileirado" quer dizer aceito pela fila de entrada do terminal, não executado. Confira o resultado em cada servidor.

### Aparência

<p align="center">
  <img src="docs/screenshots/themes.webp" alt="Nove janelas do Termora, cada uma com um tema: Nordic, Graphite, Dracula, Catppuccin Mocha, Tokyo Night, Gruvbox Dark Hard, Paper, Solarized Light e Pink Light." width="960">
</p>

São 32 temas para a interface e o terminal, entre eles Nordic (o padrão), Dracula, Catppuccin, Gruvbox, Solarized e Tokyo Night. Dá para ajustar a densidade, a transparência e o desfoque do fundo (quando o ambiente gráfico oferece), e importar esquemas de cores próprios.

<details>
<summary><b>Atalhos principais</b></summary>

| Atalho | Ação |
| --- | --- |
| `Ctrl+Shift+B` | Mostrar ou ocultar o painel de sessões |
| `Ctrl+Shift+Y` | Abrir o broadcast |
| `Ctrl+Enter` | Enviar o comando do broadcast |
| `F2` | Renomear a sessão selecionada na árvore |

A lista completa está em Configurações → Atalhos, onde quase todas as combinações podem ser trocadas.

</details>

## Mais telas

<details>
<summary><b>Túneis, transferências e editor de sessão</b></summary>

<p align="center">
  <img src="docs/screenshots/tunnels.webp" alt="Painel Túneis SSH com encaminhamentos locais, remotos e dinâmicos agrupados por sessão; dois grupos estão ativos." width="800">
</p>

<p align="center">
  <img src="docs/screenshots/transfers.webp" alt="Aba Transferências com um download em andamento, em 55%, e dois concluídos." width="800">
</p>

<p align="center">
  <img src="docs/screenshots/editor.webp" alt="Editor da sessão pg-primary, com servidor, usuário e senha salva no chaveiro." width="800">
</p>

</details>

<details>
<summary><b>Divisões, comandos salvos, importação e tema claro</b></summary>

<p align="center">
  <img src="docs/screenshots/splits.webp" alt="Janela dividida em três terminais: web-01, pg-primary e um terminal local." width="800">
</p>

<p align="center">
  <img src="docs/screenshots/commands.webp" alt="Painel de comandos salvos, em pastas e com favoritos." width="800">
</p>

<p align="center">
  <img src="docs/screenshots/import.webp" alt="Revisão da importação do OpenSSH, com cinco sessões novas marcadas." width="800">
</p>

<p align="center">
  <img src="docs/screenshots/light.webp" alt="Janela principal no tema claro Paper." width="800">
</p>

</details>

As demais telas, com todas as páginas de Configurações e os 32 temas, estão em [docs/SCREENSHOTS.md](docs/SCREENSHOTS.md).

## Segurança

- **OpenSSH do sistema.** O Termora não tem SSH próprio. Ao conectar, uma chave de host desconhecida pede confirmação; uma chave alterada é recusada, sem tocar no `known_hosts`. SFTP e túneis não perguntam: sem a chave conhecida, falham.
- **Senhas no chaveiro.** Ficam só no Secret Service e são entregues ao `ssh` no momento da conexão. O Termora não as grava em argumentos de programa, no banco de dados nem nos próprios logs. O registro de sessão, se você ligar, guarda o que o terminal mostra.
- **Dados locais.** Sessões, histórico e comandos salvos ficam em `~/.local/share/io.github.leoberbert.Termora/sessions.db`, legível só por você. Num backup, as senhas só saem cifradas com a senha que você escolher; os endereços dos servidores ficam legíveis.

O modelo completo e os limites estão em [docs/SECURITY.md](docs/SECURITY.md).

## Compatibilidade

| Distribuição ou pacote | Validação |
| --- | --- |
| Arch / CachyOS | Homologado em contêiner limpo e usado em Wayland (niri) |
| Flatpak | Testado em CachyOS, Fedora 45 e Ubuntu 26.04 ([limites](docs/PACKAGING.md#flatpak)) |
| Debian 13+ / Ubuntu 24.04+ (`.deb`) | Testado em contêineres Debian 13, Ubuntu 24.04 e 26.04 (X11) |
| Fedora (`.rpm`) | Testado em contêiner Fedora 45 (X11) |
| Binário portátil | x86_64 testado em contêineres Ubuntu 24.04, Debian 13 e Fedora 45 (X11); aarch64 não testado |

O binário portátil requer glibc 2.39+ e as bibliotecas de um desktop comum, como `libXi` e `libxkbcommon-x11`. A publicação no Flathub está planejada. Notebooks com vídeo Intel ou AMD ainda não foram testados.

Funciona em Wayland e X11. **Leitores de tela ainda não funcionam**, porque a libcosmic não expõe a árvore de acessibilidade ([validação](docs/validation/05-release-validation.md)). macOS e Windows estão fora do escopo.

## Documentação

- **Usar:** [todas as telas](docs/SCREENSHOTS.md), [mudanças](CHANGELOG.md) e [roadmap](ROADMAP.md)
- **Instalar e distribuir:** [empacotamento](docs/PACKAGING.md)
- **Entender:** [arquitetura](docs/ARCHITECTURE.md), [segurança](docs/SECURITY.md), [desempenho](docs/PERFORMANCE.md) e [decisões](docs/adr/)
- **Contribuir:** [desenvolvimento](docs/DEVELOPMENT.md), [regras do projeto](AGENTS.md), [direção visual](docs/DESIGN_SYSTEM.md) e [matriz de funcionalidades](docs/FEATURE_MATRIX.md)

## Créditos

O Termora é baseado no [COSMIC Terminal](https://github.com/pop-os/cosmic-term), do qual herda o motor do terminal, as abas e as divisões. A emulação vem do [alacritty\_terminal](https://docs.rs/alacritty_terminal), do projeto [Alacritty](https://github.com/alacritty/alacritty). Histórico e atribuições completas em [docs/UPSTREAM.md](docs/UPSTREAM.md).

---

<div align="center">

GPL-3.0-only · Feito por [Leonardo Berbert](https://github.com/leoberbert)

</div>
