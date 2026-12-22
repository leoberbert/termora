# Plano do gerenciador de sessões

**Pré-requisito:** identidade e diretórios independentes; não compartilhar nem migrar silenciosamente o COSMIC Terminal. Este plano não adiciona dependências ou código na Fase 0.

## Estado (Fase 2)

Implementado em `src/sessions/` (`mod.rs` modelo e árvore, `store.rs` SQLite, `panel.rs` interface). Verificado por testes unitários e pela interface real (Xwayland, cliques e teclado sintéticos via XTEST):

- Store: tabelas `folders`, `sessions`, `session_tags`; IDs aleatórios de 128 bits; `user_version` com migração transacional; banco de versão futura é recusado e preservado; nomes únicos entre irmãos (inclusive na raiz); FKs com `ON DELETE CASCADE`; diretório 0700 e arquivo 0600; WAL. Todo acesso ocorre numa thread dedicada aberta só quando o painel aparece pela primeira vez.
- Interface: painel recolhível (Ctrl+Shift+B, botão do cabeçalho, menu Exibir; estado persistido), favoritos, 5 recentes, árvore com contagem, pesquisa em nome/descrição/comando/tags/caminho com expansão automática, menus de contexto de sessão e pasta, editor e confirmação no próprio painel, Esc cancela. O foco do teclado sai do terminal enquanto um campo do painel está ativo.
- Lançamento: comando dividido como shell (`shlex`), sem passar por `sh -c`; diretório de trabalho opcional; a aba recebe o nome da sessão; `last_opened_at` é gravado; "Abrir todas" abre a subárvore em abas.

Não implementado nesta fase: drag-and-drop na árvore, seleção múltipla, exportação/importação, backup/restauração, variáveis de ambiente, expansão persistida entre execuções, navegação da árvore só por teclado (Tab percorre os controles, setas não). Excluir pasta remove a subárvore inteira (a confirmação mostra quantas sessões); mover filhos para o pai fica para depois.

## Estado (Fase 3)

- Migração 2 adiciona protocolo, host, porta (1–65535), usuário, método de autenticação, arquivo de chave, jump hosts, keepalive, tempo limite e o indicador `credential` (o segredo fica no keyring, chave `application`/`kind=ssh-session`/`session=<id>`). Bancos da versão 1 são migrados no lugar (teste com fixture v1).
- Sessões SSH ignoram comando e diretório locais. A busca também encontra host e usuário. Duplicar copia a configuração SSH, não o segredo. Excluir sessão ou pasta remove os segredos correspondentes depois da transação.
- Editor: tipo de conexão e autenticação por botões de opção; senha/passphrase em campo seguro; segredo existente pode ser substituído ou removido. Salvar uma sessão nova cujo segredo não pôde ser gravado desfaz a criação.
- Conexão e aba: `src/connections/` guarda `Connection` (id por tentativa, estado, tempo até conectar, código de saída) na própria aba; reconectar cria uma nova tentativa na mesma aba e descarta o token anterior.

## Modelo e invariantes

| Entidade | Dados e regras da primeira versão |
|---|---|
| Grupo | `GroupId` estável, nome, pai opcional e ordem; raiz implícita. Impedir ciclos e movimentação para descendentes; alteração de nome não altera identidade nem precisa reescrever os descendentes. |
| Sessão | `SessionId` estável e novo na duplicação; grupo opcional, nome, descrição, favorito, tags, referência a perfil visual e configuração por protocolo. Nome não é identidade; validar colisão entre irmãos e documentar regra de normalização. Não derivar ID de coluna visível. |
| Configuração local | Diretório de trabalho, shell/comando e ambiente explícitos. Reutilizar `tty::Options`, sem executar uma string concatenada a partir de entrada importada. |
| Configuração SSH | Host/IP, porta, usuário, método, referência a credencial, caminho de chave ou alias de agent, bastion/ProxyJump, timeout e keepalive. Diretório remoto e comandos de início são ações distintas, explícitas e sem execução automática em importação. Não tratar shell remoto como sandbox. |
| Conexão e aba | `ConnectionId` por tentativa, entidade visual independente; várias conexões podem apontar para o mesmo `SessionId`. Edição não altera a configuração de uma conexão já iniciada. Histórico usa IDs e estado observado; deletar sessão não envia sinal a conexões abertas. |

## Ordem de implementação

1. **Persistência local.** Criar store SQLite versionado para grupos, sessões e tags; transações para mudanças múltiplas, foreign keys por conexão, versões via `user_version`, detecção de versão futura e backup consistente. IDs em FK, índices por pai/ordem e parâmetros bindados. Provar migração de fixture antiga antes da primeira mudança de esquema. Credenciais, conexões vivas e preferências Iced não entram no banco de sessões.
2. **Leitura e edição.** Hidratar cache assíncrono no início e montar uma árvore recolhível, com foco por teclado, busca instantânea em nome/host/tags e expansão temporária de ancestrais durante a busca. Não fazer I/O a cada tecla; perfilar antes de adotar FTS. Adicionar criação/edição/renomeação, confirmação de exclusão, duplicação, favoritos e ordenação. Atualizar UI após confirmação da transação; preservar foco/seleção por ID.
3. **Organização e lançamento.** Acrescentar menu de contexto, mover por teclado e drag-and-drop, marcar múltiplos itens, abrir em abas no pane focado e manter o modo terminal convencional quando a árvore estiver oculta. Exclusão de pasta precisa de escolha explícita entre mover filhos ou apagar subárvore; persistir de forma atômica. Validar o primeiro fluxo com sessões locais.
4. **Conexões e status.** Ligar SSH à mesma ação de abrir; reaproveitar as regras de abas existentes. Reconectar a pedido com nova geração, cancelar tentativa anterior e indicar os estados que o backend realmente observa. Favoritos são vistas da mesma sessão, não cópias. Separar recentes (ordem resumida) de histórico de tentativas, com retenção local e opção de limpar.
5. **Intercâmbio.** Parser por origem com amostras sintéticas, prévia, relatório de itens ignorados, detecção de conflitos e transação de importação. Preservar hierarquia; lançar primeiro exportação e restauração versionadas sem segredos. Configurações de protocolos futuros não tornam um botão de conexão funcional antes do backend correspondente.

## Critérios verificáveis

- Criar/editar/renomear/duplicar, mover e favoritar; reiniciar e reabrir sem duplicação de IDs. Testar pasta vazia, ciclos, nomes em conflito e exclusão com descendentes.
- Preferências/caches/histórico próprios e coabitação com COSMIC Terminal. Nenhuma migração lê ou altera seus dados implicitamente.
- A árvore com entradas filtradas mostra o caminho existente; limpar pesquisa restaura a expansão original. Navegação e ações principais disponíveis sem mouse. Sem E/S na thread visual durante gravações ou abertura em lote.
- Duas abas da mesma sessão não compartilham ciclo de cancelamento; fechar um terminal não fecha o outro. Reconectar depois de cancelar ignora mensagens atrasadas; nenhum segredo em exportação, erro ou log.
