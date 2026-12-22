# ADR 0002 — SQLite para sessões, configuração nativa para preferências

**Estado:** aceito na Fase 2 — `rusqlite` 0.44 com SQLite embutido (`bundled`), para não depender da versão do sistema nem de `libsqlite3-dev` no build. Implementação em `src/sessions/store.rs`.

`cosmic_config`/RON já funciona para preferências e perfis visuais; retê-lo com ID próprio. Um arquivo RON/JSON único seria simples de inspecionar, copiar e editar, mas exigiria reescrita e validação manual de transações, integridade de árvore e histórico. SQLite oferece foreign keys, índices, migrações explícitas e backup consistente; custa uma dependência nativa ou build bundled e disciplina para lidar com locks/WAL e falhas de disco. Recomenda-se avaliar `rusqlite` no primeiro consumidor, com worker dedicado; escolher lib SQLite do sistema ou bundled como decisão de distribuição, não nesta etapa.

Grupos e sessões têm IDs estáveis; segredos são referências opacas a um store separado. Backup/exportação são formatos documentados e versionados, não um `cp` do arquivo de banco aberto. Validar versão do schema, migração transacional, restauração e permissões de arquivos auxiliares. Rejeitar versões desconhecidas para escrita e nunca substituir um banco ilegível por um vazio.
