# Direção visual

Implementado na Fase 5 (`src/design.rs`): Graphite, Obsidian, Nordic e Carbon (escuros) e Paper (claro). Os temas originais (seguir o sistema, escuro, claro) continuam disponíveis. Direção: superfícies foscas, separadores discretos e um único acento de baixa saturação por tema. A distinção entre sessão ativa, seleção, foco e erro não pode depender só de cor.

Outros 27 temas vêm dos esquemas de cores do Zashterminal (`src/ported_themes.rs`). O terminal usa as cores originais, mesmo as de baixo contraste, porque são a identidade de cada paleta. A interface parte do mesmo fundo e dos mesmos matizes, com painel, texto, acento e estados ajustados até passar nos mesmos testes de contraste dos temas próprios.

## Três camadas

| Camada | O que controla | O que não controla |
|---|---|---|
| Tema da interface | Superfícies, texto, foco, seleção, navegação, barras, estados | Cores ANSI do terminal |
| Esquema do terminal | Paleta ANSI, foreground/background, cursor e seleção | Cores da interface |
| Perfil visual | Fonte, tamanho, peso, esquema e preferências específicas da sessão | Host, autenticação ou estado da conexão |

A interface pode seguir o desktop, mas deve aceitar escolha independente. Um esquema explícito do perfil não é trocado ao alternar o tema da interface.

## Tokens candidatos

| Grupo | Tokens exploratórios |
|---|---|
| Superfícies | Principal `#111318`, painel `#171A21`, controle `#1D2129`, borda `#2B303A` |
| Texto | Primário `#DCE0E8`, secundário `#9299A8` |
| Interação | Acento `#7295C4`; sucesso `#73AD91`, alerta `#C6A66B`, erro `#C87880` |
| Geometria | Espaçamento, raio, borda e densidade por papel; sombras mínimas |
| Tipografia | UI proporcional; fonte monoespaçada, fallback e shaping do terminal preservados |

Mapear tokens para classes/estilos e tema público do libcosmic antes de tocar a biblioteca. Prototipar um painel recolhível, navegação por teclado, busca, menus de contexto e marcador de estado para cada conexão; preservar a área útil do terminal no modo sem painéis. Validar contraste de texto e controles sobre cada superfície renderizada, foco em alta densidade, escala fracionária, traduções longas e clareza do modo broadcast. A paleta não é aprovada para produção sem essa validação.

## Estado (Fase 5)

| Item | Implementação | Verificação |
|---|---|---|
| Tokens | `Palette` por tema: fundo, painel, superfície, texto, acento, sucesso, alerta, erro; raios 0/2/4/6/8/10 | — |
| Tema → libcosmic | `ThemeBuilder` público (`Theme::custom`), sem alterar a biblioteca | Captura de cada tema |
| Contraste | Texto ≥ 4,5:1 sobre fundo, painel e superfície; acento/estados ≥ 3:1; texto sobre botão de acento ≥ 4,5:1 | Teste `every_theme_meets_wcag_aa`; nas capturas, texto do painel 12,8–13,0:1 |
| Densidade | Compacta, Padrão, Espaçosa (`Density` do libcosmic); só a interface, a grade do terminal não muda | Teste e capturas |
| Paleta ANSI | O tema só escolhe o slot claro/escuro do esquema; os esquemas escolhidos não são alterados | Teste `interface_theme_keeps_terminal_schemes` |
| Estado sem depender de cor | Ícone por estado na aba SSH (formas diferentes para conectando, conectado, encerrado, falha); marcadores em texto "produção" e "túneis ativos" na lista; barra de conexão e de broadcast em texto | Código; ícones de aba não capturados |
| Traduções longas | pt-BR quebra linha no painel sem cortar | Captura em pt-BR |

Limites: com densidade diferente de Padrão, "seguir o sistema" vira uma cópia do tema do desktop no momento da escolha (mudanças posteriores do desktop só entram ao reabrir ou trocar o tema). Escala fracionária e alto contraste do sistema não foram validados (exigiriam mudar a saída do compositor em uso). Ícones próprios do app não foram desenhados; os de estado vêm do tema de ícones do sistema.

## Painel inferior compartilhado

Arquivos, Transferências, Comandos, Broadcast e Histórico de envios são abas de um único painel sob o terminal: mesmo divisor, maximizar e ocultar. A altura é lembrada por ferramenta (35 % para Arquivos, 28 % para Broadcast; no máximo 65 %). A barra lateral escolhe, o painel inferior opera e a área central executa; uma ferramenta nova entra como aba, não como outro painel.

- Âmbar marca atenção e produção (`warning_button`, `badge_style`); vermelho fica para ações destrutivas e falhas.
- Estados só afirmam o que o aplicativo observa ("Enfileirado", não "Executado").
- Um campo de painel com foco retém Ctrl+C, colar e selecionar tudo; com um diálogo aberto, nem o terminal nem os atalhos do aplicativo respondem.
- As árvores laterais (sessões e comandos) compartilham linhas, seções, menu e navegação por teclado em `src/tree_view.rs`.

## Configurações

- Diálogo de até 800 × 700 px, com categorias à esquerda (172 px; 148 px em janelas pequenas). Só o conteúdo rola; Fechar fica sempre visível.
- Alteração simples vale na hora, sem Salvar. Só o que descarta algo pede confirmação, e cancelar volta ao mesmo ponto da página.
- Páginas abertas a partir de uma categoria (esquemas de cores, perfis, senhas) ficam no mesmo diálogo, com Voltar; Esc volta e depois fecha.
- Confirmação de produção, aviso de exposição de túneis e verificação de chave de host não são configuráveis e não aparecem aqui.
