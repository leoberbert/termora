# ADR 0004 — Distribuição e execução no host em Flatpak

Status: aceito (Fase 6)

## Contexto

O Termora precisa de pacotes para Arch/AUR, Debian/Ubuntu, Fedora e Flatpak. O `rust-version` (1.93) é mais novo que o Rust dessas distribuições, exceto Arch. No Flatpak o sandbox não tem o shell nem o OpenSSH do usuário, e terminais lançados dentro dele são inúteis.

## Decisão

- Um tarball de fontes com dependências embutidas (`just dist`) alimenta todas as receitas; os builds de `.deb`, `.rpm` e Flatpak são offline.
- `.deb` e `.rpm` são construídos com Rust estável do `rustup` em CI (`dpkg-buildpackage -d`, `rpmbuild --nodeps`); o `.deb` da release usa Ubuntu 24.04 como base de glibc.
- No Flatpak, todo processo que o usuário vê (shell, comandos de perfil, `ssh`, `sftp`) roda no host por `flatpak-spawn --host`, por meio de um modo auxiliar do próprio binário (`--termora-host-spawn`) que passa variáveis por `--env-fd` e libera o terminal de controle do lado do sandbox, para que o processo no host o receba. Hooks do OpenSSH usam um script no diretório de runtime do app que executa `flatpak run --command=termora`.

## Alternativas descartadas

- Rodar shells dentro do sandbox: sem acesso ao ambiente real do usuário.
- Wrapper em `bash` para o `flatpak-spawn`: não consegue liberar o terminal de controle (`TIOCNOTTY`), então o processo no host ficava sem terminal de controle.
- `setsid --ctty` no host: o session helper do Flatpak já torna o terminal o terminal de controle do processo inicial; um segundo `setsid` recebia `EPERM`.
- Empacotar `ssh` no Flatpak: duplicaria configuração, `known_hosts` e agente do usuário.

## Consequências

- `--filesystem=host` acompanha essa permissão: sem ele, chaves, `~/.ssh/config`, envios por SFTP e preferências ficavam fora do alcance, sem ganho de segurança.
- `--talk-name=org.freedesktop.Flatpak` é uma saída completa do sandbox (igual a outros terminais em Flatpak) e `--device=all` dá o devpts do host.
- No Flatpak o broker de credenciais só confere o token de uso único (o pid do `ssh` está em outro namespace); ver [empacotamento](../PACKAGING.md).
