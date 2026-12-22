# Arquitetura

## COSMIC Terminal original

O checkout é um único pacote Rust (`cosmic-term`, edição 2024). `src/` é plano: `main`, widget e modelo do terminal, configuração, menu/atalhos, mouse, drag-and-drop, tema, localização, cache de ícones e gerenciador de senhas opcional. `res/` agrupa ícones, desktop entry e metainfo; `build.rs` gera metadados localizados em `target/xdgen`; `i18n/` contém Fluent, `color-schemes/` contém exemplos RON, e `debian/`, `flake.nix`, `justfile` e `.github/` suportam distribuição e CI. Os testes Rust do app estão no próprio `src/`, não em um workspace separado.

```mermaid
flowchart LR
  CLI[CLI e configuração] --> APP[App: update e subscriptions]
  APP --> TABS[PaneGrid e TabModel]
  TABS --> PTY[Terminal e PTY]
  PTY -->|EventProxy: pane e aba| APP
  TABS --> BOX[TerminalBox]
  PTY -->|grid e buffer de texto| BOX
  BOX --> R[Iced: wgpu ou software]
```

| Área | Fluxo verificado no código |
|---|---|
| Inicialização | [`main`](../src/main.rs#L96) lê CLI, permite executar comando e escolher diretório, pode daemonizar em Unix, inicializa o locale, carrega `Config` e executa `cosmic::app::run::<App>`. `Application::init` configura fontes, estado e tarefas iniciais. O scrollback padrão é de 100 mil linhas e `TERM` é `xterm-256color`. |
| Eventos e estado | [`App`/`Message`](../src/main.rs#L365) concentram janela, atalhos, configurações, busca e painel de contexto. [`subscription`](../src/main.rs#L3535) combina entrada, configuração, diálogo e eventos PTY. Ao receber o sender de eventos, a aplicação pode iniciar a primeira aba. Eventos para entidades que não existem mais não devem atualizar outra sessão. |
| PTY e processos | [`Terminal::new`](../src/terminal.rs#L276) cria grade `Term` do Alacritty, chama `tty::new` e inicia `EventLoop` de I/O. `Notifier` recebe input/resize; `EventProxy` coalesce `Wakeup`/`MouseCursorDirty`. Saída e título chegam ao `App`; `Drop` envia `Msg::Shutdown`, sem `join` pelo `Terminal`. Não pressupor que isso supervisiona subprocessos de serviços externos; testar encerramento em cada novo backend. |
| Texto | [`Terminal::update`](../src/terminal.rs#L779) lê células visíveis, mapeia estilos e reconcilia linhas do `cosmic_text::Buffer`; usa shaping avançado, largura monoespaçada, ligaturas/BiDi e detecção de links. O código reconhece damage, mas não restringe o trabalho às linhas danificadas. [`TerminalBox`](../src/terminal_box.rs#L405) desenha fundos, decorações, seleção, cursor e scrollbar, e envia o buffer ao renderer iced. |
| GPU | O `wgpu` padrão usa glyphon no backend iced; o backend de software usa softbuffer e tiny-skia. Shaping e acesso à grade continuam no CPU. O default pode cair no backend secundário; o rótulo da feature não prova aceleração numa execução. |
| Abas/splits | [`TerminalPaneGrid`](../src/terminal.rs#L162) usa `pane_grid::State<TabModel>`: **cada pane tem suas próprias abas**, não o inverso. Uma entidade guarda `Mutex<Terminal>`. [`view`](../src/main.rs#L3328) usa a aba ativa, incorpora menus, busca, reordenação e drag-and-drop; handlers controlam foco, resize, divisão e fechamento. Não mudar essa topologia para entregar a primeira árvore de sessões. |
| Configuração e tema | [`Config`/`Profile`](../src/config.rs#L186) usam `cosmic_config`, identidade do app e versão 1, com RON para entradas/esquemas. `Profile` já armazena comando local, diretório, título, esquema e `drain_on_exit`. [`terminal_theme`](../src/terminal_theme.rs) converte esquema ANSI em cores Alacritty. Preferências de UI podem seguir claro/escuro do sistema sem serem equivalentes a um perfil de sessão remota. |
| Idioma e atalhos | [`localize`](../src/localize.rs) embute Fluent, seleciona idioma do desktop e usa ICU para ordenação. [`shortcuts`](../src/shortcuts.rs) resolve defaults e overrides; `menu` e `mouse_reporter` preservam ações de aplicação e protocolos de mouse do terminal. |

### Dependências e plataforma

- `alacritty_terminal 0.26.0`, `cosmic-text 0.19.0`, Tokio (`sync` no manifesto, executor também via libcosmic), `regex`, `indexmap`, `serde`/`ron`; `i18n-embed`, ICU e `rust-embed` para localização. `Cargo.lock` fixa [libcosmic `772881a`](https://github.com/pop-os/libcosmic/commit/772881a0d21aa7b445e503d3dbe67ab8ceacc2d2), seu Iced 0.14 e [cosmic-files `6f249f9`](https://github.com/pop-os/cosmic-files/commit/6f249f97ed7fb4931ab21d3da51dc61c1188e024). `cargo tree` no alvo Linux confirmou `winit 0.31.0-beta.2` do fork pop-os com `x11` e `wayland`. `cosmic-files` fornece diálogos integrados; não é um cliente SFTP do produto.
- Features padrão: `dbus-config`, `wgpu` (28 no lock), `wayland` e `password_manager` (Secret Service/`secstr` opcionais). A integração de tema/observação via D-Bus e recursos Wayland podem degradar separadamente do terminal local. O gerenciador upstream guarda itens para preenchimento no terminal, não perfis SSH; suas [atribuições de serviço](../src/password_manager.rs#L433) ainda usam `com.system76.CosmicTerm`.
- Unix usa `fork` para daemonização e o PTY do Alacritty; apenas Linux usa `/proc/<pid>/cwd` para herdar diretório. Há tratamento de PID específico para Windows em `Terminal::new`, o que não comprova build nem atendimento de ConPTY no produto. Secret Service, D-Bus, seleção/drag-and-drop, decorações, metadados, IME, fontes e integração do runtime gráfico são pontos de portabilidade. Linux fora do COSMIC é avaliado em [desempenho](PERFORMANCE.md); Xwayland não prova um servidor Xorg nativo.

## Evolução incremental

Manter `Terminal`, `TerminalBox`, `mouse_reporter`, atalhos, locale, temas, bibliotecas de janela e organização atual de abas. Começar a Fase 1 trocando namespaces/empacotamento em um diff pequeno; começar a Fase 2 estendendo o estado e mensagens do `App` com uma árvore lateral, sem mover `main.rs` em massa. A chamada existente a `tty::Options`/`Terminal::new` é a fronteira inicial: a camada de conexão produz um plano de lançamento validado, a camada de terminal continua dona do PTY. O ponto de entrada de UI anexa o `ConnectionId` à entidade visual sem dependência reversa de Iced no domínio.

| Responsabilidade nova | Fronteira proposta |
|---|---|
| `sessions`, `storage` | Modelo e validação, repositório concreto SQLite e migrações; comandos/resultados tipados fora da UI. Usar worker para I/O e transações; não usar banco para cada redraw. |
| `connections` | Cada tentativa possui `ConnectionId`, token de cancelamento e geração; uma sessão persistente pode abrir várias tentativas. Eventos de uma geração encerrada não afetam reconexões novas. |
| `credentials`, `platform` | Referências opacas, integração com store do SO, resolução XDG e limitações por alvo; sem trait genérica sem segundo backend ou necessidade real de teste. |
| `ui`, `workspace` | Painel recolhível e estado visual; workspace registra organização, não credenciais. A primeira versão preserva entidades e atalhos existentes; reavaliar composição de panes/abas quando o formato de workspace exigir. |
| `importers`, `sftp`, `tunnels`, `broadcast`, `diagnostics` | Adicionar quando houver fluxo implementado. Adaptadores retornam eventos limitados/coalescidos, sem rede/disco no update. Logs sanitizados; avaliar `tracing` na primeira operação assíncrona que o justifique, mantendo compatibilidade com `log`. |

Sessão é configuração; conexão é tentativa/instância; terminal é o canal interativo; aba é a representação visual. Lógica de UI não faz I/O de rede. Progresso e output transitório são coalescidos; eventos finais e erros não podem ser descartados. Ao fechar/cancelar, o supervisor deve encerrar recursos e aguardar o filho fora da UI. Não criar Cargo Workspace antes de surgir uma fronteira estável que precise ser reutilizada por outro binário, ou uma separação comprovada de dependências, builds e testes.

### Conexões SSH (Fase 3)

`src/connections/` não depende de Iced, exceto pelo canal de eventos: `ssh.rs` (validação e argv), `mod.rs` (`Connection` e estados), `broker.rs` (socket local e registro de tentativas), `helper.rs` (modos auxiliares `--ssh-established` e askpass, despachados no início de `main` antes de qualquer UI) e `credentials.rs` (Secret Service, atrás da feature `password_manager`). `main.rs` cria o terminal SSH com o mesmo `Terminal::new` dos demais, guarda a `Connection` como dado da aba, trata `ChildExit`/`Exit` e desenha a barra de estado abaixo do terminal. O broker só é iniciado na primeira conexão SSH. Motor do terminal, renderer e PTY não mudaram; `Terminal` ganhou apenas o acessor `shell_pid()`, e o novo terminal recebe o tamanho do vizinho antes da primeira saída.

### Sessões (Fase 2)

`src/sessions/` não depende de Iced exceto `panel.rs`. O painel é o `nav_bar` do libcosmic (`Application::nav_bar`), portanto o grid de panes e as abas não mudaram. `App::open_session` reaproveita `create_and_focus_new_terminal` passando opções de inicialização de uso único, sem tocar em `Terminal::new`. Linhas da árvore, favoritos e recentes são calculados quando o catálogo, o filtro ou a expansão mudam, não em cada `view`, porque o `view` roda a cada quadro de saída do terminal.

Veja [decisões registradas](adr/0001-base-e-fronteiras.md), [plano de sessões](SESSIONS.md) e [transporte SSH](adr/0003-transporte-ssh.md).
