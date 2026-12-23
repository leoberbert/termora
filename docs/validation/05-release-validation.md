# Validação para a versão estável

Resultados por cenário. **PASS**: executado e aprovado; **FAIL**: executado e reprovado; **BLOCKED**: impedido pelo ambiente; **NOT RUN**: não executado; **N/A**: não se aplica. "Unitário" indica teste simulado, não o aplicativo em execução.

## 05A · Segurança, chaveiro e isolamento

### Ambiente

| Item | Valor |
|---|---|
| Base | `0d3217d` mais as mudanças desta etapa |
| Sistema | Linux 7.3.9 (CachyOS), x86-64 |
| Display | Xvfb (X11), OpenGL por software; Wayland nativo fica para a 05C |
| OpenSSH | 10.6p2 |
| Chaveiro | gnome-keyring 51.1, processo próprio, com prompt real do `gcr` |

Isolamento conferido antes de começar: `HOME`, diretórios XDG, `XDG_RUNTIME_DIR` e banco temporários; barramento D-Bus próprio, sem ativação do chaveiro do usuário; `sshd` locais com chaves e `known_hosts` próprios; clipboard do display virtual. Demora simulada suspendendo o processo do chaveiro (`SIGSTOP`); recusa, por uma regra do barramento. O aplicativo não recebeu atrasos artificiais.

### Cenários

| ID | Resultado | Evidência |
|---|---|---|
| A01 Sem senhas | PASS | Estado vazio com descrição |
| A02 Indisponível | PASS | Erro com Tentar novamente na página de senhas, no terminal, no SFTP e nos túneis; uma alteração que não pôde ser salva avisa mesmo com a página já fechada |
| A03 Resposta lenta | PASS | "Consultando o chaveiro…" na página e na barra de status; painéis e terminais seguem respondendo |
| A04 Cancelamento | PASS | No prompt do chaveiro e pelo Termora; nenhum `ssh` iniciado, nenhuma senha inserida |
| A05 Recusa | PASS | Mensagem própria e nova tentativa bem-sucedida depois |
| A06 Outra aba ativa | PASS | A aba que passou à frente não recebeu nada (arquivos separados por terminal, ambos vazios) |
| A07 Aba fechada | PASS | Senha descartada; reconexão pendente não inicia `ssh` |
| A08 Reconexão | PASS | Reconectar duas vezes gera um só `ssh`; terminal cuja conexão caiu não recebe a senha; se o endereço da sessão mudar durante a consulta, a senha não é usada |
| A09 Diálogo ou página fechada | PASS | Resposta tardia descartada ao fechar a página. Com o diálogo de saída aberto sobre a página, a resposta liberada não inseriu nada, nem depois de cancelar o diálogo |
| A10 Colar em sessão válida | PASS | Recebida uma vez, só pelo terminal de origem |
| A11 Excluir e cancelar | PASS | Conferido no chaveiro |
| A12 Excluir e confirmar | PASS | Conferido no chaveiro |
| A13 Vazamentos | PASS | Senhas fictícias ausentes do banco, da configuração, dos logs, do `argv` e do ambiente do Termora e do `ssh` |

### Senha remota

Dois servidores SSH de teste (`asyncssh`) que registram cada senha recebida, em portas diferentes.

| Cenário | Resultado | Recebido |
|---|---|---|
| Conectar | PASS | Servidor 1: a senha correta, uma vez |
| Cancelar durante a consulta | PASS | Nada; nenhum `ssh` iniciado |
| Trocar de aba durante a consulta | PASS | Servidor 1: uma vez; a outra aba, nada |
| Mudar o destino durante a consulta | PASS | Nada em nenhum dos dois |

### Defeitos encontrados e corrigidos

1. Falha do chaveiro ia só para o log; a página mostrava uma lista vazia.
2. A senha a colar era vinculada à aba, não à tentativa de conexão.
3. Resposta tardia era aceita depois de fechar e reabrir a página, ou de cancelar.
4. Mudar o endereço da sessão durante a consulta usava a senha atual no endereço antigo.
5. Renomear uma senha para um nome existente apagava a outra.
6. Editar uma senha depois de renomeá-la terminava em erro.
7. O gerenciador de senhas não pedia para desbloquear um chaveiro trancado.
8. Sem chaveiro não era possível conectar digitando a senha no terminal, embora a política de segurança preveja isso.
9. Fechar a janela pelo gerenciador de janelas encerrava túneis e transferências sem a confirmação que o botão Fechar já pedia.
10. Redimensionar o seletor de arquivos alterava o tamanho que o Termora supunha para a própria janela (encontrado na leitura do mesmo trecho; sem teste dedicado).

### Limites

- Senha remota testada contra um servidor `asyncssh`; PAM e desafios `keyboard-interactive` não foram executados.
- KWallet e KeePassXC não foram testados.

### Verificação automatizada

124 testes unitários e 9 de ponta a ponta aprovados; `cargo fmt --check` e `cargo clippy -D warnings` limpos.

## 05B, 05C e 05D

NOT RUN.
