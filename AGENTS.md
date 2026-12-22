# Regras de desenvolvimento

- Trabalhe por etapas do [roadmap](ROADMAP.md). Leia a [arquitetura](docs/ARCHITECTURE.md) e o [upstream](docs/UPSTREAM.md) antes de alterar os pontos de integração.
- Preserve `alacritty_terminal`, PTY, shaping e `TerminalBox`. Corrija o motor só com justificativa e evidência; mantenha mudanças do motor separadas das funcionalidades de produto. Não introduza GTK, Electron, Tauri, WebView ou um fork de libcosmic sem decisão explícita.
- Deixe `App` orquestrar mensagens e widgets. Sessões, persistência e conexões não dependem de Iced; operações de disco, rede e keyring potencialmente bloqueantes rodam fora da UI. Identificadores persistentes, conexões, terminais e entidades visuais têm ciclos de vida distintos.
- Não copie código do Zash sem revisão de procedência, licença e atribuições. Preserve avisos e créditos do COSMIC Terminal. Não use configurações nem segredos do usuário como fixtures.
- Não implemente criptografia ou SSH próprios. Aplique a [política de segurança](docs/SECURITY.md), inclusive a testes de conexão, transferências, importadores e diagnósticos.
- Não adicione dependências ou abstrações sem um consumidor e uma necessidade comprovada. Prefira erros tipados e tratamento recuperável a `unwrap` e `expect` em fluxos operacionais.
- Verifique formatação, Clippy e testes pertinentes, conforme [desenvolvimento](docs/DEVELOPMENT.md). Valide mudanças gráficas na interface e mudanças de ciclo de vida com cancelamento e encerramento de filhos.
- **Desempenho em toda etapa:** priorize desempenho nos testes e decisões. Ao final de cada etapa, meça o tempo (build, testes e o protocolo da [baseline](docs/PERFORMANCE.md): janela pronta, RSS/CPU em repouso, lote PTY, encerramento), compare com a baseline e registre o resultado em `docs/PERFORMANCE.md` antes de declarar a etapa concluída. Regressão sem justificativa bloqueia a etapa.
- Documente alterações observáveis no `CHANGELOG.md`; registre decisões de arquitetura em `docs/adr/`. Distinga evidência estática, resultado executado e trabalho planejado.
