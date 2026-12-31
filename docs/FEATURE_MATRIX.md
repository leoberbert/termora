# Matriz de funcionalidades

Revisões e licenças em [Upstream](UPSTREAM.md). **Sim**: caminho funcional identificado no código; não significa teste de runtime do Zash. **Parcial**: escopo menor, capacidade externa ou evidência incompleta, conforme a célula. **—**: não identificado no código inspecionado. Prioridades: **P0** base/independência, **P1** sessão/SSH, **P2** ferramentas profissionais, **P3** expansão. Complexidade para este projeto: **B** baixa (integração existente), **M** média (novo fluxo/domínio), **A** alta (subsistema próprio ou fronteira de segurança/plataforma).

| Funcionalidade | COSMIC Terminal | Zash Terminal | Trabalho no produto | Complexidade | Dependências | Prioridade |
|---|---|---|---|---|---|---|
| Shell, PTY, scrollback, busca no buffer | Sim: Alacritty + widget próprio | Sim: VTE; busca na barra da janela [Z4] | Preservar; não reutilizar VTE | B | PTY, renderer | P0 |
| Abas e splits horizontal/vertical | Sim: abas por pane, foco, reorder, fechamento [C1] | Sim: tabs com drag/reorder, split e restauração de layouts [Z8] | Preservar topologia inicial; adaptar rótulos, ações e indicadores | M | `PaneGrid`, entidades | P0 |
| Renomear/duplicar aba, fechar outras, cor ambiental | Parcial: título por perfil/OSC e ações de abas [C1] | Parcial: menus e ações de abas [Z8]; conjunto completo não confirmado | Completar os fluxos faltantes, distinguir ações de aba e sessão | M | Estado de UI | P2 |
| Perfis e preferências | Sim: perfis locais, RON, fontes/opacity e atalhos customizados [C2] | Sim: preferências, atalhos, temas e opções de conexão [Z9] | Preservar UI inicial, separar namespace e referência visual | M | `cosmic_config`, Fluent | P0 |
| CRUD, renomear, duplicar sessão | Parcial: perfis de comandos locais, sem catálogo remoto [C2] | Sim: ações e operações de modelo [Z1] | Criar catálogo versionado, validação e editor | A | Sessões, SQLite | P1 |
| Árvore de pastas/subpastas, menus e drag-and-drop | —; drag de abas não é árvore de sessões [C1] | Sim: árvore, contexto, movimentos entre pastas [Z1][Z2] | Árvore integrada, grupos estáveis, validação de ciclos e acessibilidade | A | Grupos, modelos Iced | P1 |
| Pesquisa de sessões e favoritos | —; busca apenas no terminal/perfis | Sim: filtro de árvore, expansão de resultados, seção favoritos [Z2] | Filtro em memória, favoritos como projeção | M | Cache de catálogo | P1 |
| Abrir sessão/seleção em abas | Parcial: abre perfis em abas [C1] | Parcial: abre sessão/ações de árvore, restaura layouts [Z2][Z8] | Abrir uma ou várias no pane ativo, conferir cada resultado | M | Catálogo, lançamento PTY | P1 |
| Histórico e recentes | — | Sim: histórico local e painel; registro usa nome/host/tipo [Z3] | IDs estáveis, status observado, expiração, limpezas locais | M | Sessões, conexões, SQLite | P2 |
| SSH interativo | Parcial: pode executar `ssh` no PTY, sem gerenciar SSH | Sim: construção OpenSSH, sessões remotas e status [Z5][Z6] | Supervisor e adaptador PTY inicial, cancelamento | A | OpenSSH e PTY | P1 |
| Senha/chave/passphrase/agent/keyboard-interactive | Parcial: cliente externo pode interagir via terminal | Parcial: senha/chave/passphrase e caminho keyboard-interactive, integração do agent a validar por ambiente [Z5][Z6] | Interação nativa OpenSSH e prova de autenticação/agent; sem análise de prompts | A | OpenSSH, agent, store do SO | P1 |
| Known hosts e fingerprint | Somente cliente externo | Sim: preflight do fluxo de janela, `accept-new` no lançamento e política distinta no teste de conexão [Z5] | Política única e segura; confirmar novo host, rejeitar mudança | A | OpenSSH, política de trust | P1 |
| ProxyJump, bastion, keepalive e timeout | Somente cliente externo | Sim: opções no builder [Z5] | Modelo tipado, validação e cobertura com bastion local | M | OpenSSH e config | P1 |
| Status, erros e reconexão | Parcial: eventos de processo/título, sem estado autenticado | Sim: monitor e retry; sucesso inferido pelo fluxo do terminal [Z6] | Estados observáveis, timeout, cancelamento e geração da conexão | A | Supervisor, eventos confiáveis | P1 |
| Credenciais armazenadas | Parcial: Secret Service para preenchimento de senha, sem associação às sessões [C3] | Sim: campo do modelo, armazenamento protegido/keyring dependentes da configuração [Z1] | Adaptador do SO, namespace isolado, referências estáveis | A | Secret Service e UI | P1 |
| SFTP e operações de arquivos | —; há diálogo `cosmic-files`, não painel SFTP | Sim: `sftp` interativo e gerenciador remoto por SSH; usa `rsync` quando disponível, SFTP batch no fallback [Z7] | Navegação CRUD, permissões, arquivos ocultos, sincronização opcional de diretório | A | Adaptador SFTP, catálogo, UI | P2 |
| Transferências, fila, progresso e cancelamento | — | Parcial: gerenciador de jobs/progresso/cancelamento; detalhe de progresso depende do transporte [Z7] | Worker, fila limitada, paralelismo, DnD e erros/cancelamento | A | SFTP, mensagens coalescidas | P2 |
| Túneis SSH (`-L`, `-R`, `-D`) | Somente cliente externo | Parcial: várias entradas `-L` no SSH, escopo do processo principal; `-R`/`-D` e gerenciador independente não identificados [Z5] | Perfis e supervisor independentes, bind loopback, conflitos e reconexão | A | Forwarding OpenSSH | P2 |
| Broadcast | — | Sim: barra de comando com pane atual, grupo, todos e seleção; destinos resolvidos no envio [Z4] | Capturar IDs ao habilitar, feedback persistente, confirmação para produção | A | IDs de conexões, input de UI | P2 |
| Importar OpenSSH, PuTTY, Multi PuTTY, mRemoteNG | — | Sim: importadores e ações de UI [Z1][Z10] | Prévia por formato, preservar grupos, não executar comandos importados | A | Parsers, SQLite | P2 |
| Importar SecureCRT | — | Sim: diretório `Sessions`, hierarquia por INI e mapeamento SSH; o código referencia `Password V2` [Z1][Z10] | Importar metadados e pastas. Não recuperar senhas protegidas; permitir redigitação ou fonte autorizada do fornecedor | M | Parser INI, prévia, revisão de licença | P2 |
| Importar Zash, exportar catálogo, backup/restaurar | — para sessões; há import/export de esquema de cores [C2] | Parcial: JSON de sessões e backup/restauração `.7z`; exportação seletiva sem segredos não identificada [Z1][Z11] | Formato versionado sem segredos, importador Zash explícito e backup transacional | A | Stores, validação e migração | P2 |
| Workspaces e atividade lateral | Parcial: panes/janelas e drawer; sem layout persistente de conexões | Sim: sidebar, layouts e histórico [Z3][Z8][Z9] | Painel recolhível e layouts com IDs, sem reconectar silenciosamente | A | UI, catálogo, conexões | P2 |
| Serial, Telnet e raw | Somente ferramentas externas no PTY | Sim: tipos no modelo e builder para ferramentas disponíveis [Z12] | Avaliar Serial separadamente; não confundir Telnet/raw com transporte seguro | A | Adaptadores de dispositivo | P3 |
| Extensões profissionais e diagnóstico | `log`, hyperlinks, mouse, atalhos, diálogo de arquivos | Paleta de comandos, scripts, transcrição, monitoração, TFTP e IA configurável [Z12] | Priorizar diagnósticos sanitizados; não assumir adoção das integrações opcionais | A | Definir escopo e consentimento | P3 |

## Estado no Termora (Fase 3)

SSH interativo, autenticação por chave/agente/senha digitada, passphrase ou senha guardada no keyring, known hosts (confirmação de chave nova, recusa de chave alterada), ProxyJump/keepalive/timeout como opções validadas, estados conectando/conectado/falha/perdida e reconexão manual: implementados e testados (ProxyJump só até o OpenSSH aceitar a opção). Reconexão automática, histórico de tentativas, keyboard-interactive com senha guardada e túneis: não implementados.

## Estado no Termora (Fase 4)

| Funcionalidade | Estado | Verificação |
|---|---|---|
| Túneis `-L`/`-R`/`-D` | Implementado: gerenciador por sessão, editor estruturado, prontidão confirmada pelo OpenSSH, erros classificados, confirmação de exposição (inclusive `-R`), bloqueio de encaminhamentos herdados, tempo limite de início, proteção ao editar/excluir/sair | Testes com sshd local: `-L`/`-D`/`-R`, porta ocupada, `-R` recusado, login recusado, host key desconhecida, jump host, IPv6, `ssh -G`; indicador nas abas não implementado |
| SFTP | Implementado: navegar, ocultos, mkdir, renomear, chmod, excluir, upload, download, fila (1 a 4, configurável), progresso de download, cancelamento | Teste com sshd local (nomes com espaço, aspas, `*` e `[]`; arquivo-isca não afetado; 50 MB; cancelamento) |
| Arquivos locais | Implementado: gerenciador nos terminais locais, na pasta do shell; acompanha o `cd` (exceto no Flatpak). Navegar, ocultos, mkdir, renomear, chmod, excluir, abrir, copiar caminho | Testes automáticos e interface; ver [validação](validation/05-release-validation.md) |
| Broadcast | Implementado: seleção explícita por terminal SSH, campo de comando no painel inferior, confirmação para produção, resultado por terminal, histórico em memória | Testes unitários de seleção, validação, confirmação, queda e ausência de reenvio; interface exercitada com 3 e 4 conexões a `sshd` local, divisões, download SFTP simultâneo e queda durante a revisão |
| Comandos salvos | Implementado: pastas, favoritos, busca, editor, detalhes no painel inferior, envio só pelo compositor do broadcast (destino único fixo ou seleção). Sem arrastar e soltar, recentes, parâmetros, importação ou exportação | Testes unitários de validação, persistência, ids, destino fixo e troca de rascunho; interface exercitada com terminal local e SSH, queda do destino, confirmação PROD e transferência SFTP simultânea. Copiar e colar exercitados em display virtual |
| Histórico de comandos | Implementado, desligado por padrão: só envios do compositor, destinos e resultados, busca, filtros, retenção, exclusão. Sem período personalizado, detecção de segredos ou exportação | Testes unitários de gravação, retenção, exclusão (texto ausente dos arquivos), filtros e envio não registrado; interface em display virtual, com área de transferência própria. Resultados mistos vistos com dados simulados |
| Histórico | Implementado para conexões SSH | Testes de store e de `Connection`; interface: falha e fechamento registrados |
| Workspaces | Implementado sem divisões (abas no painel atual) | Testes de store; interface: salvar, reabrir, excluir |
| Importação/exportação | `~/.ssh/config`, Zash e SecureCRT (com senhas, à parte), Termora; backup com as senhas das sessões e do menu Senhas cifradas por uma senha escolhida, ou sem elas | Testes de parser, de importação transacional, de senha errada e de arquivo alterado; interface: exportar, restaurar num perfil vazio e conectar |
| Drag-and-drop no SFTP, sincronizar o SFTP com o diretório do terminal, reconexão automática de túneis, restaurar divisões | Não implementado | — |

## Evidência de código

- **C1**: [`App`](../src/main.rs#L3328), [`TerminalPaneGrid`](../src/terminal.rs#L162), [`menu`](../src/menu.rs).
- **C2**: [`config.rs`](../src/config.rs#L186), [`terminal_theme.rs`](../src/terminal_theme.rs), [`shortcuts.rs`](../src/shortcuts.rs).
- **C3**: [`password_manager.rs`](../src/password_manager.rs#L433) e integração opcional do [`Cargo.toml`](../Cargo.toml).

Referências Zash, sob `src/zashterminal/` no [commit auditado](https://github.com/leoberbert/zashterminal/tree/705f70019c412bf6175de80a828f3b87fbdb2445/src/zashterminal):

| Fonte | Código ou ponto de entrada |
|---|---|
| Z1 | `sessions/operations.py:75–317` (CRUD/duplicação), `:325–804` (importadores), `sessions/models.py:90`, `:266` (credenciais) e `sessions/storage.py:231` (gravação JSON). |
| Z2 | `sessions/tree.py:129–229` (busca), `:606–684` (DnD), `:765–780` (favoritos), `:1066` (contexto). |
| Z3 | `data/connection_history.py:28`, `ui/widgets/history_panel.py:61`, `window.py:1260` (registro). |
| Z4 | `ui/window_search_broadcast.py:99–180` (escopos), `:231–312` (envio e seleção). |
| Z5 | `terminal/spawner.py:401` (terminal remoto), `:512` (SFTP interativo), `:918` (teste SSH), `:1079–1235` (OpenSSH, forwarded ports, keepalive e autenticação); `window.py:1151–1182` (preflight de host key). O teste Zash tem verificação de chave desabilitada: não é precedente para este produto. |
| Z6 | `terminal/manager_ssh.py:235` (reconexão), `:526–644` (monitor), `tests/test_passphrase_and_reconnect.py`. |
| Z7 | `filemanager/manager.py:1940` (contexto remoto), `:2417` (permissões), `filemanager/operations.py:397–690` (transportes), `filemanager/transfer_manager.py:165–273` (jobs e cancelamento). |
| Z8 | `terminal/tabs.py:237` (drag de abas), `:2547` (splits), `ui/actions.py:1071` (gravar layout). |
| Z9 | `settings/manager.py:139`, `ui/dialogs/preferences_dialog.py:215`, `:1272` (atalhos), `ui/window_ui.py:733` (rail). |
| Z10 | `ui/actions.py:751` (seleção do diretório SecureCRT), `:857`, `:918`, `:992` (outros formatos). |
| Z11 | `utils/backup.py:27–177` (backup explícito, pode incluir segredos; não usar como modelo de exportação). |
| Z12 | `terminal/device_command.py:77`, `terminal/script_engine.py:100`, `utils/transcript.py:70`, `filemanager/tftp_server.py:27`, `ui/command_palette.py`, `ui/widgets/monitor_panel.py` e `terminal/ai_assistant.py`. |
