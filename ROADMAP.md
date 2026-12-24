# Roadmap

O Termora é exclusivo de Linux (Wayland e X11); macOS e Windows estão fora do escopo.

O Termora é baseado no COSMIC Terminal, de quem mantém o motor do terminal, as abas e as divisões. Nenhuma capacidade nova é anunciada antes da verificação correspondente.

| Fase | Entrega | Critério de saída |
|---|---|---|
| 0 · Fundação | Históricos, inventário, arquitetura e baseline original | Commit reproduzível, resultados e limites registrados em [desempenho](docs/PERFORMANCE.md) |
| 1 · Independência | ID provisório, binário/metadados, namespaces próprios, atribuição | Coexistência com COSMIC Terminal; terminal local, abas, splits, copiar/colar, atalhos e configuração validados fora do COSMIC Desktop em Wayland e X11 |
| 2 · Sessões | Modelo versionado, SQLite, árvore recolhível, CRUD, pesquisa, favoritos e abertura em abas | Dados persistem após reinício; migrações, backup, edição, movimentação e abertura múltipla cobertos pelo [plano](docs/SESSIONS.md) |
| 3 · SSH | Supervisionar OpenSSH no PTY, opções validadas, credenciais do sistema, reconexão e estados observáveis | Testes locais de autenticação, chave desconhecida/alterada, erro, timeout, desconexão e cancelamento sem processos órfãos |
| 4 · Ferramentas | Importação/exportação, histórico, SFTP, túneis, broadcast e workspaces | Entregar e testar cada fluxo separadamente; observabilidade sanitizada, transferência cancelável e proteções de broadcast |
| 5 · Visual | Temas próprios, densidade, tokens, ícones e acessibilidade | Nenhum redesign bloqueia as fases anteriores; tema de UI não altera automaticamente a paleta ANSI explícita |
| 6 · Distribuição | CI/release e pacotes Linux | Validar Arch/AUR, Flatpak, Debian/Ubuntu e Fedora; considerar AppImage após testar integração nativa e GPU |

Fase 1 implementada: identidade, namespaces e coexistência verificados. Fase 2 implementada para sessões locais (ver [plano e estado](docs/SESSIONS.md) e [medições](docs/PERFORMANCE.md)); drag-and-drop, exportação/backup e seleção múltipla ficaram para depois. Pendentes de smoke: Secret Service em runtime, instalação de ícones e Xorg nativo. Fase 3 implementada com OpenSSH no PTY (ver [ADR 0003](docs/adr/0003-transporte-ssh.md), [segurança](docs/SECURITY.md) e [medições](docs/PERFORMANCE.md)); reconexão automática, keyboard-interactive com senha guardada e ProxyJump bem-sucedido não foram verificados de ponta a ponta. Fase 4 implementada (túneis, SFTP, broadcast, histórico, workspaces, importação/exportação; ver [funcionalidades](docs/FEATURE_MATRIX.md) e [medições](docs/PERFORMANCE.md)); a validação pela interface ficou parcial. Fase 5 implementada (temas, densidade, tokens, marcadores de estado sem depender de cor, contraste verificado; ver [design](docs/DESIGN_SYSTEM.md)); escala fracionária e ícones próprios não validados. Fase 6 implementada (pacotes construídos e instalados em contêineres limpos; Flatpak com shell e SSH no host; ver [empacotamento](docs/PACKAGING.md)); o workflow de release rodou no GitHub e gerou todos os pacotes e o binário portátil (x86_64 e aarch64); a publicação no AUR/Flathub ainda não foi feita (ver [empacotamento](docs/PACKAGING.md#ci-e-cd-dos-pacotes)). Fase 7 (portabilidade) cancelada: o Termora é exclusivo de Linux. Não misturar a independência do aplicativo com SQLite, SSH ou mudanças no desenho do terminal. Ver [prioridades por funcionalidade](docs/FEATURE_MATRIX.md).

## Consolidação e bloqueios da versão estável

Consolidação feita (ver [changelog](CHANGELOG.md) e [medições](docs/PERFORMANCE.md)). Configurações, personalização e consistência visual também feitas. Chaveiro, isolamento de credenciais, SFTP, túneis e rede instável validados (ver [validação](docs/validation/05-release-validation.md)). Antes de publicar uma versão estável falta validar no aplicativo em execução:

- Leitor de tela: bloqueado pela libcosmic, que não envia a árvore de acessibilidade ao sistema (ver [validação](docs/validation/05-release-validation.md)). Wayland nativo e teclado estão validados.
- Pacote nativo no CachyOS/Arch e Flatpak para as demais distribuições, nesta prioridade. Regressão em outras distribuições antes de cada versão, não a cada etapa.

Etapa 05E (segurança, consolidação e migração) implementada e aguardando homologação do usuário. Próxima: 05D, pacote Arch/CachyOS e Flatpak. Depois da 1.0: restaurar, mover e destacar abas, log automático, paleta de comandos, busca em todos os terminais e exportação seletiva.
