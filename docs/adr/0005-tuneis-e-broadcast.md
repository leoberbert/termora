# ADR 0005 — Prontidão de túneis pelo OpenSSH e identidade dos destinos de broadcast

**Estado:** aceito e implementado.

## Túneis: "Ativo" vem do OpenSSH, não de um tempo

Um grupo de túneis roda `ssh -v -N -T -o ExitOnForwardFailure=yes`. O grupo só fica ativo depois de `Entering interactive session` (contado uma vez por salto de jump host) e, com `-R`, de `forwarding_success: all expected forwarding replies received`.

- Alternativas: esperar um intervalo fixo ou testar a porta local. A primeira é uma suposição; a segunda abre conexões pelo túnel e não cobre `-R`.
- Custo: essas mensagens não são API estável do OpenSSH. Se mudarem, o grupo não fica ativo e falha pelo tempo limite de início; não há falso "Ativo".
- `ssh -G` roda antes para recusar encaminhamentos herdados do `ssh_config`, que o Termora não mostraria.
- Parar sinaliza o grupo de processos, para encerrar também jump hosts.

## Broadcast: o destino é a tentativa de conexão

O destino é `Connection::id`, criado a cada tentativa. Sessão salva, aba e painel não servem como identidade: a mesma sessão pode estar em duas abas, e uma aba reconectada mantém a mesma entidade visual com outro shell por trás.

- Reconectar tira o terminal da seleção. A fila de entrada pertence ao `Terminal` daquela tentativa e é descartada com ele, então nada pendente chega à conexão nova.
- O envio usa a cópia confirmada de comando e destinos e reconfere id e estado antes de cada escrita.
- O resultado é "Enfileirado": a escrita no PTY ocorre na thread do `alacritty_terminal`, que não informa conclusão. Observar a escrita exigiria alterar o motor.
