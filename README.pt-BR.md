<div align="center">
  <img src="assets/Banner.jpg" alt="Banner do Diver Down" />
  <br />
  <br />
  <p><b>Idiomas:</b> <a href="README.md">English</a> | Português (Brasil) (este arquivo)</p>
</div>

---

O Diver Down é um aplicativo leve e multiplataforma que roteia **apenas o tráfego do Discord** (chat, login, voz, vídeo e compartilhamento de tela) através de uma VPN WireGuard, mantendo o restante do seu sistema na conexão normal. Desenvolvido nativamente em Rust para Windows e Linux, possui uma interface gráfica unificada utilizando [egui](https://github.com/emilk/egui).

Sem configurações de proxy, sem extensões de navegador e sem a necessidade de rotear todo o seu PC por uma VPN. Apenas o Discord, em um túnel isolado.

> **Sobre o nome:** Diver Down é um Stand de _JoJo's Bizarre Adventure: Stone Ocean_ capaz de esconder coisas dentro de objetos sólidos. É uma metáfora para um app que esconde os pacotes do Discord dentro de um túnel WireGuard enquanto o resto do sistema opera normalmente. (Sem afiliação com Hirohiko Araki ou Shueisha).

## Por que usar?

Uma VPN tradicional roteia todo o tráfego da sua rede por um único servidor. Isso é um exagero (e muitas vezes mais lento) se o seu único objetivo é contornar um bloqueio regional, evitar limites de taxa ou mascarar seu IP para chamadas de voz no Discord. O Diver Down cria um adaptador de rede virtual e garante que **apenas** os pacotes do Discord passem por ele. Seu navegador, jogos e downloads continuam usando a sua conexão normal.

## Como funciona

O app utiliza o [sing-box](https://github.com/SagerNet/sing-box) para criar um adaptador TUN ligado ao seu túnel WireGuard. O tráfego é roteado **pelo nome do processo**. No Linux, o modo `stack=system` pode fazer o tráfego de outros aplicativos aparecer passando pela interface TUN para ser classificado; isso não significa que ele esteja saindo pelo WireGuard. Apenas os processos selecionados usam o outbound `vpn`; o restante usa `direct` vinculado à interface física. Diferente de uma simples flag `--proxy-server` (que afeta apenas TCP), isso garante que o tráfego UDP (voz e vídeo) também seja capturado corretamente.

No Linux, o app busca pelos processos `Discord`, `DiscordCanary`, `DiscordPTB`, `DiscordDevelopment`, `equibop` e `vesktop` (cobrindo pacotes oficiais, Flatpaks, Snaps e alternativas populares). Como a captura de tráfego por processo exige privilégios de administrador, o app solicita elevação via UAC no Windows e `pkexec` (ou `sudo`) no Linux.

> **Nota:** As regras detalhadas do `config.json` gerado pelo app estão documentadas diretamente em `src/config.rs`.

## Recursos Principais

- **Túnel exclusivo para o Discord:** Captura todo o tráfego do aplicativo, incluindo chamadas de voz e vídeo (UDP).
- **Base de Código Unificada:** A mesma interface, lógica de túnel e formato de configuração rodam de forma idêntica no Windows e no Linux.
- **Auto-Recuperação:** Verifica a conectividade após conectar. Se o túnel derrubar sua internet, o app desfaz as mudanças automaticamente. Um monitor em segundo plano reinicia a VPN caso a conexão caia posteriormente.
- **Gerenciamento de Perfis:** Importe arquivos `.conf` uma vez e alterne facilmente entre servidores VPN através de um menu.
- **Tratamento de Elevação Seguro:** Se o `pkexec` ou UAC falhar, o app exibe erros claros e comandos de correção específicos para a sua distribuição Linux, em vez de falhar silenciosamente.
- **Diagnósticos Integrados:** Visualize a interface de rede ativa, o status do agente polkit e os logs ao vivo diretamente no app, com botões para copiar e exportar.
- **Inicialização Automática (Autostart):** Pode rodar em segundo plano na inicialização do sistema através de uma Tarefa Agendada (Windows) ou serviço `systemd` (Linux), aguardando conectividade real antes de ativar a VPN.

## Estrutura do Projeto

```text
src/
  main.rs                 Ponto de entrada: elevação, modo headless e interface
  config.rs               Leitura de .conf e geração do config.json do sing-box
  profiles.rs             Gerenciamento de perfis VPN salvos
  tunnel.rs               Ciclo de vida do túnel e monitoramento de saúde da rede
  singbox.rs              Download, execução e supervisão do processo sing-box
  gui/                    Interface gráfica modular e painel de diagnósticos
  platform/
    mod.rs                Abstração multiplataforma
    windows.rs            UAC, Tarefas Agendadas e detecção de interface via `route`/`netsh`
    linux.rs              Elevação via pkexec/sudo, systemd e detecção via `ip route`
packaging/
  linux/                  Arquivo .desktop base
  aur/PKGBUILD            Script de build para Arch Linux
  flatpak/                Esqueleto de manifesto Flatpak
  appimage/build.sh       Script de build para AppImage
  windows/*.iss           Script do instalador Inno Setup
```

## Compilando

Requer uma toolchain Rust estável atualizada.

```sh
# Linux (Nativo)
cargo build --release

# Windows
cargo build --release

# Cross-compilando para Windows a partir do Linux:
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

> **Nota sobre o Windows:** As interações com a API Win32 em `src/platform/windows.rs` precisam ser validadas em hardware Windows real antes de uma release oficial.

No Linux, a compilação exige os headers de desenvolvimento GTK/X11/Wayland para a interface. No Debian/Ubuntu: `sudo apt install libgtk-3-dev libxcb1-dev libxkbcommon-dev`.

## Rodando

### Windows

Para uma instalação organizada, gere o executável e compile o instalador com o Inno Setup:

```powershell
cargo build --release
iscc packaging\windows\diver-down.iss
```

O instalador será gerado em `target/installer/diver-down-setup.exe` e instalará o aplicativo em `C:\Program Files\Diver Down`. Ele também pode criar atalhos no Menu Iniciar e na Área de Trabalho.

O aplicativo mantém o `sing-box`, `wintun.dll`, configurações, perfis e logs dentro da pasta instalada. Como a pasta fica em `Program Files`, o aplicativo solicita elevação pelo UAC antes de criar ou atualizar esses arquivos.

Não execute o `diver-down.exe` diretamente da pasta de downloads se quiser uma instalação organizada; use o instalador.

### Linux

```sh
./diver-down
```

Na primeira execução, o app solicitará privilégios de administrador (`pkexec` ou `sudo`) para criar a interface virtual TUN.

Para instalar um binário local ou o release Linux em `~/.local/bin`:

```sh
./packaging/linux/install.sh target/release/diver-down
```

Para instalar globalmente em `/usr/local/bin`:

```sh
sudo ./packaging/linux/install.sh --system target/release/diver-down
```

Remova a instalação de usuário com:

```sh
./packaging/linux/install.sh --uninstall
```

1. Clique em **Select VPN config file & Install**.
2. Escolha um arquivo `.conf` do WireGuard fornecido pela sua VPN.
3. O app baixará o `sing-box` (e o `wintun` no Windows), configurará as rotas e iniciará o túnel.

Todo o estado da aplicação (binários, configurações, perfis e logs) fica salvo na mesma pasta do executável no Windows, ou em `~/.local/share/diver-down` no Linux.

## Limitações Conhecidas

- **Todas as instâncias do Discord são tuneladas:** Como a rota é baseada no nome do processo, qualquer Discord aberto passará pela VPN.
- **A TUN pode aparecer no caminho de outros aplicativos no Linux:** Com `auto_route` e `stack=system`, o kernel encaminha o tráfego pela TUN para o sing-box classificar. Aplicativos não selecionados devem sair pelo outbound direto, não pelo WireGuard.
- **Requer Root/Admin:** Alterar rotas do sistema obrigatoriamente exige elevação de privilégios.
- **Falso Positivo em Antivírus:** Softwares de segurança corporativa podem sinalizar o app por tentar criar adaptadores virtuais de rede silenciosamente.
- **Limite do Snap/Flatpak no Linux:** O kernel do Linux limita o campo `comm` a 15 caracteres. O nome `DiscordDevelopment` vira `DiscordDevelopm`, o que pode causar falhas na identificação desta versão específica.
- **Bandeja do sistema:** Fechar a janela minimiza o app para a bandeja; use o menu da bandeja para reabrir ou sair.
- **Sem Assinatura (Windows):** O executável do Windows ainda não possui certificado, o que ativará o alerta do SmartScreen.

## Contribuindo

Issues e PRs são muito bem-vindos. Testes e melhorias do módulo `src/platform/windows.rs` em um ambiente Windows real são especialmente valorizados.

## Licença

MIT.
