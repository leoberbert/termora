# ADR 0008 — Senhas no backup, cifradas com uma senha escolhida

**Estado:** aceito e implementado.

## Decisão

O backup continua um JSON com as sessões legíveis. Quando o usuário mantém "Incluir as senhas" marcada, ele ganha o campo `passwords`: um arquivo [age](https://age-encryption.org/v1) em texto, fechado com a senha do backup. Dentro dele há uma lista com a posição, os dados completos da sessão e a senha de cada uma.

- **Nunca em claro.** Não existe opção de exportar senhas sem a senha do backup, que tem no mínimo 8 caracteres e é digitada duas vezes. Ela não é guardada. As senhas vão da memória para o arquivo já cifradas, sem arquivo temporário legível.
- **Cada senha só volta para a sua sessão.** A parte legível pode ser alterada por quem tiver o arquivo. Se o servidor, o usuário ou outro dado da sessão mudar, a senha dela não é importada e a sessão é apontada; sem isso, trocar o endereço levaria a senha a outro servidor.
- **Senhas do menu Senhas** vão na mesma lista, com o nome no lugar da sessão. Ao restaurar, um nome que já existe com outra senha é mantido e apontado. Como a lista está fechada, a revisão não sabe se há alguma: quando todas as sessões já existem, ainda dá para importar só as senhas.
- **Sem a senha do backup, as sessões ainda voltam**, desmarcando a importação das senhas.
- **Tudo ou nada ao exportar.** Se o chaveiro não responder, nenhum arquivo é gravado: um backup incompleto só seria notado na restauração. Uma senha que não está mais no chaveiro é apontada pelo nome da sessão.
- O arquivo não diz quais sessões têm senha, só que há senhas.

O formato continua na versão 1: o campo é opcional, e os backups sem senha não mudam.

## Alternativas

- **`.7z` com senha, como o Zashterminal.** Mesma ideia para o usuário. Exigiria gravar as senhas num arquivo temporário ou uma biblioteca de 7z, para um formato cuja cifra não detecta alteração.
- **Montar a cifra com Argon2 e ChaCha20-Poly1305.** Menos dependências, mas um formato só nosso, contra a regra de não implementar criptografia própria.
- **Cifrar o arquivo inteiro.** Esconderia também os servidores, mas esquecer a senha perderia tudo.

## Custo

A biblioteca `age` traz cerca de 50 crates, a maioria de tipos de chave que o Termora não usa. Só entram com o recurso `password_manager`. Medições em [PERFORMANCE](../PERFORMANCE.md).

Qualquer implementação de age abre as senhas sem o Termora: `jq -r .passwords backup.json | age -d`.
