# Upstream

| Papel | Projeto | Revisão de referência | Licença declarada |
|---|---|---|---|
| Código-base | [pop-os/cosmic-term](https://github.com/pop-os/cosmic-term) | [`82c36f04fb0c6f1121947234a0682dab4ee7dd16`](https://github.com/pop-os/cosmic-term/commit/82c36f04fb0c6f1121947234a0682dab4ee7dd16), `master`, versão do crate `1.12.0` | `GPL-3.0-only` |
| Referência funcional | [leoberbert/zashterminal](https://github.com/leoberbert/zashterminal) | [`705f70019c412bf6175de80a828f3b87fbdb2445`](https://github.com/leoberbert/zashterminal/commit/705f70019c412bf6175de80a828f3b87fbdb2445), versão `0.8.72` | `GPL-3.0-or-later` |

`upstream` aponta para `https://github.com/pop-os/cosmic-term.git`; `origin` permanece o repositório do produto. `foundation` parte diretamente da revisão acima, com o histórico do COSMIC Terminal, sem snapshot vendorizado nem clone raso. O `main` inicial foi deixado no commit `578f38047987901bff02c5a331049ba316e3cd91`: README, `.gitignore` e aviso MIT originais continuam intactos nessa branch. A licença MIT desse bootstrap não rege a aplicação derivada. Nenhuma branch foi publicada nesta etapa.

## Integração futura

1. Buscar `git fetch upstream`. Comparar o último hash adotado com o candidato antes de atualizar. Revisar `Cargo.lock`, licenças, `src/main.rs`, `src/terminal.rs`, `src/terminal_box.rs` e recursos/identificadores.
2. Integrar `upstream/master` em uma branch descartável de integração derivada da branch do produto. Não reescrever história publicada. Manter commits de atualizações upstream, adaptações de plataforma e funcionalidades separados.
3. Repetir build/testes com `--locked`, smoke em Wayland/X11 e o recorte da [baseline](PERFORMANCE.md) que for afetado. Registrar novo hash e conflitos relevantes.
4. Enviar correções genéricas ao upstream quando couber. Não resolver divergência com um segundo renderer ou um fork de libcosmic por padrão.

## Iced em `crates/iced`

Cópia de `iced_graphics`, `iced_renderer`, `iced_tiny_skia`, `iced_wgpu` e `iced_winit` (MIT, licença em `crates/iced/LICENSE`) da libcosmic `772881a0d21aa7b445e503d3dbe67ab8ceacc2d2`, com a recuperação da placa de vídeo e o desenho sem ela mais rápido; motivo e desenho no [ADR 0007](adr/0007-iced-com-recuperacao-da-placa.md). Os `Cargo.toml` têm as dependências do workspace original escritas por extenso.

Ao atualizar a libcosmic: comparar os cinco crates com a revisão antiga para isolar os ajustes, copiar os da nova revisão, reaplicá-los e atualizar o hash acima. Se o upstream já tiver os dois ajustes, remover a pasta e o `[patch]`.

## softbuffer em `crates/softbuffer`

Cópia do [softbuffer da System76](https://github.com/pop-os/softbuffer) (tag `cosmic-4.0`, `c2b2c19ddb38ff17495643699f97cb1f2064a1be`; MIT ou Apache-2.0), sem exemplos, testes e bancadas, com uma correção trazida do softbuffer 0.4.5: aceitar janelas com transparência no X11. Sem ela, o desenho sem a placa de vídeo não abre no X11. Sai, com o `[patch]`, quando a libcosmic usar uma versão que a inclua.

## Ícones

`res/icons/*-symbolic.svg` vêm do COSMIC Terminal e do [cosmic-icons](https://github.com/pop-os/cosmic-icons) (CC-BY-SA-4.0 e GPL-3.0-only), da System76; `checkbox`, `starred`, `non-starred` e `view-grid` vêm do [adwaita-icon-theme](https://gitlab.gnome.org/GNOME/adwaita-icon-theme) (LGPL-3.0-or-later ou CC-BY-SA-3.0-US), do GNOME. Sem alterações, exceto os do estado do sistema e do painel lateral, que são do Termora.

## Divergências deliberadas da Fase 1

Renomeados: pacote/binário (`termora`), ID da aplicação `io.github.leoberbert.Termora` (`src/identity.rs`, única fonte para código, janela, namespace de configuração e Secret Service), recursos desktop/AppStream/ícones, tipo MIME do drag de abas (`x-termora/tab`) e pacotes Debian. Mantidos para facilitar a integração futura: o crate de tradução (`cosmic_term`, via `i18n.toml`), as chaves Fluent `cosmic-terminal`/`comment` não usadas, os nomes de esquemas embutidos `COSMIC Dark/Light` (persistidos em configuração) e os diretórios `CosmicTk`/`CosmicTheme.*` do toolkit, que aparecem no config home ao lado dos do aplicativo e são compartilhados com o COSMIC Terminal (não verificado se algum arquivo é escrito neles).

## Coexistência verificada

Dois processos simultâneos (`/usr/bin/cosmic-term` e `termora`), mesmo `XDG_CONFIG_HOME`/`DATA`/`STATE`/`CACHE` vazios, Wayland (niri), três cenários: perfil padrão (RON em `cosmic/<app-id>/v1/`) semeado só para o ID antigo, só para o novo e para ambos. Em todos, os dois `app_id` apareceram como janelas distintas; cada binário executou apenas o perfil do seu ID (marcadores `OLDCFG`/`NEWCFG` conforme o cenário) e nenhum arquivo foi criado sob o ID do outro. `data`, `state` e `cache` permaneceram vazios. O Secret Service usa o atributo `application=<app-id>` (alteração estática em `src/password_manager.rs`; não exercitado em runtime). Alteração de configuração pela UI e persistência entre execuções não foram exercitadas por falta de injeção de teclado. O ícone ainda é o do COSMIC Terminal, renomeado; deve ser trocado antes de qualquer distribuição.

Preservar o [texto GPLv3](../LICENSE), os cabeçalhos existentes, os créditos a System76/COSMIC e ao ecossistema Alacritty. Na Fase 1 marcar claramente a versão como derivada, com data, apresentação independente e acesso à licença e ao código-fonte correspondente da distribuição. Revisar dependências e assets antes de distribuir. O Zash foi consultado como referência funcional; nenhum código ou dependência dele foi incorporado. Os valores de cor dos 27 esquemas em `src/ported_themes.rs` vêm dele (revisão `705f700`), a pedido do autor dos dois projetos; muitos são paletas conhecidas (Dracula, Nord, Catppuccin, Solarized e outras), citadas pelo nome original.
