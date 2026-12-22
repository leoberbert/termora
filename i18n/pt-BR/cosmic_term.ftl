cosmic-terminal = Terminal
comment = Emulador de terminal do ambiente COSMIC
app-name = Termora
app-description = Emulador de terminal derivado do COSMIC Terminal
menu-about-app = Sobre o Termora…
keywords = Comando;Shell;Terminal;Console;CLI;
new-terminal = Novo terminal

# Context Pages


## About

repository = Repositório
support = Suporte

## Color schemes

color-schemes = Esquemas de cores
rename = Renomear
export = Exportar
delete = Excluir
import = Importar
import-errors = Erros de Importação

## Profiles

profiles = Perfis
name = Nome
command-line = Linha de comando
tab-title = Título da aba
tab-title-description = Sobrescrever o título da aba padrão
add-profile = Adicionar perfil
new-profile = Novo perfil
make-default = Tornar padrão
working-directory = Diretório de trabalho
hold = Manter
remain-open = Continuar aberto depois que o processo secundário terminar.

## Settings

settings = Configurações

### Appearance

appearance = Aparência
theme = Tema
match-desktop = Estilo do sistema
dark = Estilo escuro
light = Estilo claro
syntax-dark = Esquema de cores escuro
syntax-light = Esquema de cores claro
default-zoom-step = Incremento de zoom
opacity = Opacidade do fundo

### Font

font = Fonte
advanced-font-settings = Configurações avançadas de fonte
default-font = Fonte
default-font-size = Tamanho da fonte
default-font-stretch = Esticamento da fonte
default-font-weight = Peso padrão da fonte
default-dim-font-weight = Peso da fonte fraca
default-bold-font-weight = Peso da fonte em negrito
use-bright-bold = Usar negrito brilhante

### Splits

splits = Divisões
focus-follow-mouse = Foco de digitação segue o mouse

### Advanced

advanced = Avançado
show-headerbar = Mostrar cabeçalho
show-header-description = Mostrar o cabeçalho ao clicar no menu com o botão direito do mouse
# Find
find-placeholder = Localizar...
find-previous = Localizar o anterior
find-next = Localizar o próximo

# Menu


## File

file = Arquivo
new-tab = Nova aba
new-window = Nova janela
profile = Perfil
menu-profiles = Perfis...
close-tab = Fechar aba
quit = Encerrar

## Edit

edit = Editar
copy = Copiar
paste = Colar
select-all = Selecionar tudo
find = Localizar
clear-scrollback = Limpar histórico de rolagem

## View

view = Exibir
zoom-in = Aumentar texto
zoom-reset = Redefinir zoom
zoom-out = Diminuir texto
next-tab = Próxima aba
previous-tab = Aba anterior
split-horizontal = Dividir horizontalmente
split-vertical = Dividir verticalmente
pane-toggle-maximize = Maximizar ou restaurar o quadro
menu-color-schemes = Esquemas de cores...
menu-settings = Configurações...
menu-about = Sobre o Terminal...
open-link = Abrir link
menu-password-manager = Senhas...
passwords-title = Senhas
add-password = Adicionar senha
password-input = Senha
password-input-description = Descrição
add-another-keybinding = Adicionar outra combinação de teclas
cancel = Cancelar
close-window = Fechar janela
copy-or-sigint = Copiar ou SIGINT
disable = Desabilitar
focus-pane-down = Focar o quadro abaixo
focus-pane-left = Focar o quadro à esquerda
focus-pane-right = Focar o quadro à direita
focus-pane-up = Focar o quadro acima
keyboard-shortcuts = Atalhos de teclado
menu-keyboard-shortcuts = Atalhos de teclado...
no-shortcuts = Sem atalhos
password-manager = Gerenciador de senhas
paste-primary = Colar primário
replace = Substituir
reset-to-default = Restaurar padrão
shortcut-capture-hint = Pressione a combinação de teclas
shortcut-group-clipboard = Área de transferência
shortcut-group-other = Outro
shortcut-group-tabs = Abas
shortcut-group-window = Janela
shortcut-group-zoom = Zoom
shortcut-replace-body = { $binding } já está atribuído a { $existing }. Substituir por { $new_action }?
shortcut-replace-title = Substituir atalho?
tab-activate = Ativar aba { $number }
toggle-fullscreen = Alternar para tela cheia
type-to-search = Digite para pesquisar...
copy-link = Copiar link
tab-new-inherit-working-directory = Novas abas e janelas usam o diretório atual
tab-new-inherit-working-directory-description = Abrir novas abas e janelas no diretório de trabalho da aba ativa
show-pane-borders = Mostrar bordas do quadro
window-header = Cabeçalho da janela
move-tab-left = Mover a aba para a esquerda
move-tab-right = Mover a aba para a direita

## Sessions
save = Salvar
toggle-sessions = Mostrar/ocultar painel de sessões
sessions-title = Sessões
sessions-create-session = Nova sessão
sessions-create-folder = Nova pasta
sessions-new-session = + Sessão
sessions-new-folder = + Pasta
sessions-search = Buscar sessões…
sessions-loading = Carregando…
sessions-empty = Nenhuma sessão ainda. Use “+ Sessão” para criar uma.
sessions-no-match = Nenhuma sessão encontrada.
sessions-favorites = FAVORITOS
sessions-recent = RECENTES
sessions-all = TODAS AS SESSÕES
sessions-open = Abrir em nova aba
sessions-open-all = Abrir todas em abas
sessions-edit = Editar…
sessions-edit-session = Editar sessão
sessions-edit-folder = Editar pasta
sessions-duplicate = Duplicar
sessions-delete = Excluir
sessions-favorite = Favorita
sessions-unfavorite = Remover dos favoritos
sessions-name = Nome
sessions-description = Descrição
sessions-command = Comando (vazio: shell padrão)
sessions-directory = Diretório de trabalho
sessions-tags = Tags (separadas por vírgula)
sessions-folder = Pasta
sessions-top-level = (Nível superior)
sessions-delete-session-body = Excluir a sessão “{ $name }”? Isso não pode ser desfeito.
sessions-delete-folder-body = Excluir a pasta “{ $name }” e { $count ->
    [one] a sua 1 sessão
   *[other] as suas { $count } sessões
}? Isso não pode ser desfeito.
sessions-protocol = Tipo de conexão
sessions-protocol-local = Shell ou comando local
sessions-protocol-ssh = SSH (OpenSSH)
sessions-host = Host (nome, IP ou alias do ssh_config)
sessions-port = Porta (vazio: padrão)
sessions-user = Usuário (vazio: padrão)
sessions-auth = Autenticação
sessions-auth-auto = Automática (agente, chaves, senha)
sessions-auth-key = Somente chave pública
sessions-auth-password = Somente senha
sessions-identity-file = Arquivo de chave privada (opcional)
sessions-proxy-jump = Jump hosts (usuário@host:porta, separados por vírgula)
sessions-keepalive = Intervalo de keepalive, segundos (opcional)
sessions-timeout = Tempo limite de conexão, segundos (opcional)
sessions-secret = Senha ou passphrase da chave (guardada no keyring do sistema)
sessions-secret-stored = Há um segredo no keyring; digite para substituí-lo
sessions-secret-remove = Remover o segredo guardado
sessions-secret-unavailable = Armazenamento seguro indisponível nesta build
sessions-secret-invalid = O segredo não pode conter quebras de linha
sessions-number-invalid = { $field }: informe um número inteiro
ssh-connecting = Conectando a { $target }…
ssh-connected = Conectado a { $target }
ssh-connected-in = Conectado a { $target } em { $ms } ms
ssh-unverified = SSH para { $target } (estado da conexão não observável)
ssh-closed = Sessão encerrada
ssh-failed = Não foi possível conectar a { $target } (código de saída do ssh { $code }); veja a saída acima
ssh-lost = Conexão com { $target } perdida
ssh-killed = O ssh foi encerrado
ssh-reconnect = Reconectar
ssh-close = Fechar aba
sessions-tunnels = Túneis: L 8080:host:80, R 9000:localhost:3000, D 1080 (separados por vírgula; escutam em 127.0.0.1 salvo endereço explícito)
toggle-broadcast = Broadcast para vários terminais
tunnels-title = Túneis
tunnels-empty = Nenhuma sessão SSH tem túneis. Adicione-os no editor da sessão.
tunnels-stopped = Parado
tunnels-starting = Iniciando…
tunnels-running = Ativo
tunnels-failed = Falhou: { $error }
tunnels-ended = A conexão do túnel terminou
tunnels-exit-error = o ssh terminou com erro
tunnels-exposed = ⚠ Escuta em endereço que não é loopback: acessível por outras máquinas
tunnels-start = Iniciar túneis
tunnels-stop = Parar túneis
history-title = Histórico
history-empty = Nenhuma conexão registrada ainda.
history-clear = Limpar histórico
history-closed = encerrada
history-failed = falhou
history-lost = conexão perdida
history-cancelled = cancelada
workspaces-title = Workspaces
workspaces-help = Um workspace reabre, na ordem, as sessões salvas abertas agora em abas. Divisões e abas locais que não são sessões não são salvas.
workspaces-name = Nome do workspace
workspaces-save = Salvar abas abertas
workspaces-open = Abrir
workspaces-item = { $name } ({ $count })
data-title = Importar / exportar
data-help = Importações vão para uma pasta nova e nunca trazem senhas. Exportações e backups contêm só configurações; segredos ficam no keyring.
data-import-openssh = ~/.ssh/config
data-import-zash = Zash Terminal (sessions.json)…
data-import-securecrt = SecureCRT (pasta Sessions)…
data-import-termora = Backup do Termora…
data-export = Exportar / backup…
data-import-from = Importar de:
data-imported = { $count ->
    [one] 1 sessão importada
   *[other] { $count } sessões importadas
} em “{ $folder }”.
data-exported = Salvo em { $path }
sftp-open = Arquivos (SFTP)
sftp-title = SFTP · { $name }
sftp-close = Fechar
sftp-connecting = Conectando…
sftp-connection-closed = A conexão SFTP foi encerrada. Abra a sessão no terminal uma vez para aceitar a chave do host ou digitar a senha, ou guarde a senha na sessão.
sftp-mkdir = Nova pasta
sftp-upload = Enviar…
sftp-hidden = Mostrar ocultos
sftp-download = Baixar
sftp-rename = Renomear
sftp-chmod = Permissões
sftp-rename-label = Novo nome para “{ $name }”
sftp-mkdir-label = Nome da pasta
sftp-chmod-label = Modo de “{ $name }” (atual { $mode }), ex.: 644
sftp-delete-file-body = Excluir o arquivo remoto “{ $name }”?
sftp-delete-dir-body = Excluir a pasta remota “{ $name }”? Só pastas vazias podem ser excluídas.
sftp-invalid-name = Informe um nome sem “/”
sftp-invalid-mode = Informe um modo octal como 644 ou 0755
sftp-queued = na fila
sftp-uploading = enviando { $size }
sftp-done = concluído
sftp-cancelled = cancelado
sftp-clear = Limpar concluídos
broadcast-all = Todos
broadcast-none = Nenhum
broadcast-pane = Este painel
broadcast-placeholder = Comando para enviar aos terminais selecionados
broadcast-confirm-production = Enviar para produção
broadcast-send = Enviar para { $count }
broadcast-off = Desligar
broadcast-active = BROADCAST LIGADO → { $count ->
    [one] 1 terminal
   *[other] { $count } terminais
}
broadcast-sent = enviado para { $count }
density = Densidade da interface
density-description = Espaçamento de painéis, listas e diálogos. A grade do terminal não muda.
density-compact = Compacta
density-standard = Padrão
density-spacious = Espaçosa
sessions-production-marker = produção
sessions-tunnels-marker = túneis ativos
ssh-invalid-host = O host deve ser um nome, endereço IP ou alias do ssh_config, sem espaços
ssh-invalid-user = O usuário não pode começar com "-" nem conter espaços
ssh-invalid-port = A porta deve estar entre 1 e 65535
ssh-invalid-identity = O caminho do arquivo de chave é inválido
tunnel-invalid-port = "{ $value }" não é uma porta (1-65535)
tunnel-invalid-fields = "{ $spec }" tem número errado de campos
tunnel-invalid-host = "{ $host }" não é um host de destino válido
tunnel-duplicate-port = A porta { $port } é usada por dois túneis
tunnel-invalid-address = "{ $address }" não é um endereço válido
tunnel-port-busy = { $address }:{ $port } já está em uso ({ $error })
ssh-invalid-jump = Jump host inválido "{ $hop }": use [usuário@]host[:porta], separados por vírgula
ssh-invalid-seconds = Keepalive e tempo limite devem estar entre 1 e { $max } segundos
sftp-up = Pasta acima
sftp-refresh = Atualizar
