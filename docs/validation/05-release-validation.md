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

## 05B · Resiliência de SSH, SFTP e túneis

### Ambiente

Base `d57b812` mais as mudanças desta etapa; mesmo sistema, OpenSSH e isolamento da 05A. O Termora e os servidores rodaram num namespace de rede próprio, só com loopback, e a rede foi moldada nele com `tc netem`; a rede do usuário não foi tocada. SFTP e túneis usaram o `sshd` do sistema; os terminais dos cenários B29 e B32 a B34 e B36, um servidor `asyncssh` que registra cada linha recebida (o `sshd` sem privilégios não abre PTY dentro do namespace).

### SFTP e seletor de arquivos

| ID | Resultado | Evidência |
|---|---|---|
| B01 Trocar de sessão com o seletor aberto | PASS | Nada enviado a nenhum dos servidores; aviso no gerenciador |
| B02 Trocar de pasta com o seletor aberto | PASS | As duas pastas inalteradas; aviso |
| B03 Fechar durante a seleção | PASS | Escolha descartada, com aviso |
| B04 Cancelar o seletor | PASS | Nenhuma transferência criada |
| B05 Cancelar envio | PASS | Durante o envio só existe um nome temporário; removido ao cancelar |
| B06 Cancelar download | PASS | Pasta local vazia depois |
| B07 Cancelar na fila | PASS | Nenhum processo iniciado para ela |
| B08 Queda durante envio | PASS | Falha explícita, nome final ausente, aviso de que o temporário pode ter ficado (e ficou) |
| B09 Queda durante download | PASS | Falha explícita, nenhum arquivo local, itens na fila não iniciados |
| B10 Reconectar após falha | PASS | Nada reenviado; volta à mesma pasta; Tentar novamente conclui, com hash igual |
| B11 Sessões diferentes | PASS | Um gerenciador por vez: com transferências ativas, abrir outro servidor é recusado com aviso. Uma listagem real do servidor A, entregue depois da troca para o B, não alterou arquivos, caminho, seleção nem estado do B (capturas idênticas antes e depois; o atraso foi feito no cliente `sftp` da fixture) |
| B12 Reduzir o limite | PASS | Duas em curso continuaram com limite 1; depois só uma por vez |
| B13 Sair durante transferência | PASS | Confirmação; cancelar mantém a transferência; sair não deixa `ssh`, `sftp` nem arquivo parcial local |
| B14 Destino já existente | PASS | Arquivo criado durante o envio ficou intacto; falha explicada |
| B15 Integridade | PASS | Hash igual em envio e download, inclusive com perda de pacotes |

### Túneis

| ID | Resultado | Evidência |
|---|---|---|
| B16 Cancelar na inicialização | PASS | Cancelado aos 0,3, 0,8, 1,6 e 2,6 s com 500 ms de latência: processo encerrado em 0,12 s, porta livre |
| B17 Cancelar e iniciar em seguida | PASS | Com 500 ms de latência, nunca mais de um processo; termina ativo e respondendo |
| B18 20 ciclos | PASS | 20 de 20 sem processo nem porta restante |
| B19 Host key desconhecida | PASS | Falha com orientação; nada aceito |
| B20 Host key alterada | PASS | Bloqueado; `known_hosts` idêntico (hash) |
| B21 Jump host válido | PASS | Ativo só com o destino; também com o salto definido em `~/.ssh/config` (ponta a ponta) |
| B22 Falha no jump host | PASS | Nunca ativo; mensagem cita o servidor intermediário |
| B23 Host key alterada no jump host | PASS | Bloqueado com a mensagem de chave alterada |
| B24 Encaminhamento herdado no jump host | PASS | O `LocalForward` do salto não abriu porta |
| B25 Falha de encaminhamento remoto | PASS | Classificada como encaminhamento remoto |
| B26 Remoto em loopback | PASS | Confirmação com aviso sobre GatewayPorts |
| B27 Sair com túneis | PASS | Nenhum `ssh`, porta livre |
| B28 Editar sessão ativa | PASS | Pede parar os túneis antes de salvar; os túneis seguiram ativos |

### Rede instável

| ID | Resultado | Evidência |
|---|---|---|
| B29 Latência e perda (500 ms, 5%) | PASS | Interface responde (configurações abertas em menos de 0,4 s, incluindo a captura) enquanto o SSH conecta |
| B30 SFTP com perda (200 ms, 2%) | PASS | 6 MiB em 29 s, progresso crescente, hash igual |
| B31 Túnel com 500 ms | PASS | Ativo aos 4,4 s, já com a porta aberta e respondendo |
| B32 Interrupção de 5 s | PASS | Conexão mantida; o que foi digitado chegou uma vez |
| B33 Interrupção prolongada | PASS | Detectada em 11,6 s com keepalive de 3 s |
| B34 Rede restabelecida | PASS | Reconexão manual; o comando perdido não foi reenviado (registro do servidor) |
| B35 Destino do túnel fora do ar | PASS | Túnel continua ativo; volta a responder com o serviço |
| B36 Queda simultânea | PASS | Três terminais, um túnel e uma transferência: todos detectados em 12,5 s, cada um com seu estado; RSS 265 → 262 MiB |

Perfis de 100 ms e 300 ms sem perda: túnel ativo em 0,9 s e 2,5 s, já respondendo, e comandos no terminal entregues uma vez.

### Defeitos encontrados e corrigidos

1. Envios e downloads eram gravados direto no nome final. Agora usam um nome temporário e só o arquivo completo recebe o nome, sem nunca substituir outro.
2. Depois de uma queda, a fila continuava: o `sftp` abria uma conexão própria sem o controle do gerenciador.
3. Reconectar voltava à pasta inicial; um envio seguinte ia para o lugar errado.
4. Respostas atrasadas de um servidor podiam aparecer no gerenciador de outro.
5. Quebra de linha no nome de um arquivo local virava um comando adicional do `sftp`, que aceita comandos locais.
6. Um jump host vindo de `~/.ssh/config` fazia o túnel aparecer ativo antes de alcançar o destino.
7. Chave de host alterada, desconhecida e falha do servidor intermediário tinham mensagens genéricas ou erradas.
8. Teclas digitadas no seletor de arquivos acionavam atalhos do Termora.
9. Renomear um arquivo remoto podia substituir outro criado depois da última listagem.

10. Ao iniciar um túnel, o resumo do painel quebrava em duas linhas e o botão Cancelar saía de baixo do ponteiro.
11. No gerenciador de arquivos, uma chave de host alterada mostrava o texto bruto do OpenSSH, que ensina a contornar o aviso.

### Limites

- Sem keepalive na sessão, uma queda silenciosa só é percebida pelo tempo limite do TCP, que pode levar vários minutos.
- Um arquivo temporário (`.termora-….part`) pode ficar no servidor se a conexão cair ou se o Termora for encerrado durante um envio; não é removido depois.
- Digitar na janela principal com o seletor aberto também aciona a busca do seletor (comportamento do cosmic-files).

### Verificação automatizada

130 testes unitários e 11 de ponta a ponta aprovados (6 e 2 novos); `cargo fmt --check` e `cargo clippy -D warnings` limpos.

## 05C e 05D

NOT RUN.
