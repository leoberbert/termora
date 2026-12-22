# ADR 0001 — Base COSMIC Terminal, integração por fronteiras existentes

**Estado:** aceito para a Fase 0.

Adotar o histórico e a implementação do COSMIC Terminal, conforme [upstream](../UPSTREAM.md), e manter Iced/libcosmic, `alacritty_terminal`, PTY e `TerminalBox`. Integrar sessões pela UI do `App` e lançamento do PTY, sem trocar layout de panes, renderer ou workspace Cargo nesta etapa.

Alternativas rejeitadas: reescrever o frontend agora criaria trabalho em IME, mouse, fontes, clipboard e seleção; encapsular todo o upstream em uma cópia vendorizada dificultaria reaplicar correções; separar crates sem API consumida duplicaria configuração e dependências. A consequência é manter parte do estado de UI concentrada no `App` até que os fluxos de produto revelem fronteiras naturais. Reavaliar somente com evidência de regressão, dependência ou necessidade de reutilização.
