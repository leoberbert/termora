# ADR 0006 — Comandos salvos no banco de sessões e envio por um único compositor

**Estado:** aceito e implementado.

## Armazenamento

`commands` e `command_folders` são a migração 4 do `sessions.db`. As pastas são próprias, não as das sessões: apagar uma pasta de servidores não pode apagar comandos.

- Alternativa: arquivo separado. Exigiria outra thread, outra política de permissões e outro versionamento para o mesmo tipo de dado.
- Custo: um binário anterior recusa o banco atualizado, em vez de abri-lo parcialmente.

## Envio

A biblioteca não envia. Ela preenche o rascunho de `broadcast`, que já valida, confirma produção e registra o resultado por terminal.

- O compositor tem um destino único opcional, identificado pelo id da tentativa de conexão ou, em terminal local, por um id do mesmo contador guardado na aba.
- Destino único encerrado continua sendo o destino, indisponível. Voltar para a seleção do broadcast é um ato explícito: a troca automática enviaria o comando a outros servidores.
- Terminais locais continuam fora do broadcast coletivo.

## Histórico de envios (migração 5)

O histórico tem uma única fonte, o banco; a visão lateral e a aba do painel inferior leem os mesmos registros. Os destinos são copiados, não referenciados: renomear ou apagar uma sessão não muda o que foi enviado.

- Alternativa: manter a lista em memória e gravar em paralelo. Seriam dois históricos com regras de exclusão diferentes.
- Custo: sem gravação ligada não há lista de envios, só o último resultado.
