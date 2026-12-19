<div align="center">
  <img src="assets/Banner.jpg" alt="Banner do Diver Down" />
  <br />
  <br />
  <p><b>Idiomas:</b> <a href="README.md">English</a> | Português (Brasil) (este arquivo)</p>
</div>

---

# Diver Down

O Diver Down é um aplicativo desktop leve, desenvolvido em Rust para Windows e Linux, que roteia **apenas o tráfego selecionado da família Discord** por uma VPN WireGuard usando sing-box. O restante do sistema continua usando a conexão normal. A interface gráfica é construída com [egui](https://github.com/emilk/egui).

## Por que usar?

Uma VPN de túnel completo encaminha todos os aplicativos pela VPN. O Diver Down cria um adaptador TUN e aplica split-tunnel por processo, mantendo navegador, jogos, downloads e outros aplicativos na conexão normal enquanto o tráfego do Discord usa o WireGuard.

## Clientes suportados

O filtro de processos reconhece:

- **Discord:** Stable, Canary, PTB, Development e Discord Phoenix.
- **Equibop.**
- **Vencord** e **Equicord** quando usam um processo próprio ou um processo do Discord.
- **Vesktop.**

A ação **Abrir Discord** / **Abrir Equibop** primeiro encerra somente as instâncias antigas do cliente selecionado, aguarda brevemente a liberação dos locks do Electron/Phoenix e então inicia o cliente novamente. Isso garante que o novo processo seja criado depois que o túnel estiver pronto. Abrir o Discord nunca encerra o Equibop, e abrir o Equibop nunca encerra o Discord.

## Como funciona

O aplicativo gera uma configuração do sing-box a partir de um arquivo `.conf` do WireGuard. A interface TUN se chama `diver-down` nos dois sistemas operacionais. As regras de roteamento selecionam os processos dos clientes para o outbound WireGuard `vpn`; o restante usa o outbound `direct` vinculado à interface física ativa.

A API local compatível com Clash fica restrita a `127.0.0.1:19090`. O worker de telemetria a utiliza para solicitar medições reais de latência pelo outbound `vpn` do sing-box. O aplicativo também valida com SHA-256 os arquivos baixados do sing-box e do Wintun antes da instalação.

A criação do adaptador TUN, a alteração de rotas e o gerenciamento do serviço systemd exigem elevação. O Windows usa UAC. No Linux, a GUI sempre roda como o usuário comum da sessão gráfica, com acesso nativo ao Wayland, D-Bus e à bandeja; ela invoca o mesmo binário como um `--linux-helper` validado via `pkexec` apenas para essas ações privilegiadas do túnel/systemd. Discord e Equibop são abertos como o usuário da sessão.

## Recursos

- **Split-tunnel do Discord:** Inclui voz, vídeo, compartilhamento de tela e tráfego UDP.
- **Suporte ao Discord Phoenix:** Detecção de processos e abertura por atualizador ou instalação independente no Windows e Linux.
- **Reinício do cliente antes da abertura:** Evita que um cliente iniciado durante o boot permaneça fora do roteamento pretendido pelo túnel.
- **Perfis:** Importe configurações WireGuard e alterne entre perfis VPN salvos.
- **Telemetria em tempo real:** Duração, taxas de download/upload pela interface TUN, alvo/PIDs ativos, endpoint WireGuard e latência medida pelo túnel. A latência exibida é uma medição HTTP ponta a ponta pelo túnel, portanto normalmente é maior que o ping UDP interno da chamada de voz do Discord.
- **Diagnósticos:** Logs recolhíveis em tempo real com ações para copiar e exportar.
- **Bandeja do sistema:** Fechar a janela a oculta em vez de sair. Clique esquerdo ou duplo clique esquerdo restaura e foca a janela; clique direito abre o menu da bandeja.
- **Auto-recuperação:** Verificações de conectividade e monitor em segundo plano reiniciam ou desfazem o túnel quando necessário.
- **Inicialização automática:** Tarefa Agendada no Windows ou integração com systemd no Linux.
- **Arquivos protegidos:** Configuração e perfis usam contas de administrador/SYSTEM no Windows e permissões Unix restritas no Linux.

## Artefatos da release

Baixe o arquivo adequado na página de releases do GitHub:

- **Instalador Windows:** `Diver-Down-Setup.exe`
- **Executável portátil Windows:** `Diver-Down-Portable-Windows.exe`
- **AppImage Linux:** `Diver-Down-Linux.AppImage`
- **Arquivo Linux:** `diver-down-linux-amd64.tar.gz`
- **Pacote Arch:** `PKGBUILD` em `packaging/aur/`
- **Nix Flake:** `flake.nix`

O instalador Windows registra o aplicativo e pode criar atalhos no Menu Iniciar e na Área de Trabalho. A desinstalação pelo Painel de Controle ou pelas Configurações do Windows também encerra o aplicativo e remove binários baixados em runtime, perfis, logs, diagnósticos e arquivos de configuração.

## Instalação e uso

### Windows

Baixe `Diver-Down-Setup.exe` na página da release e execute-o aceitando o UAC normal. O arquivo portátil pode ser executado diretamente quando não for desejada uma instalação.

O aplicativo armazena os arquivos de runtime ao lado do executável instalado, normalmente em `C:\Program Files\Diver Down`.

Para gerar o instalador localmente:

```powershell
cargo build --release --locked
iscc packaging\windows\diver-down.iss
```

### Linux

Execute o AppImage diretamente ou instale o arquivo da release com `install.sh`. O script pode ser usado a partir de um checkout, baixado como artefato da release ou baixado sozinho:

```sh
chmod +x Diver-Down-Linux.AppImage
./Diver-Down-Linux.AppImage

./packaging/linux/install.sh diver-down-linux-amd64.tar.gz

curl -fsSL https://raw.githubusercontent.com/SoulBreathe/Diver-Down/v0.1.21/packaging/linux/install.sh -o install.sh
chmod +x install.sh
./install.sh --version 0.1.21
```

Para instalar globalmente:

```sh
sudo ./packaging/linux/install.sh --system diver-down-linux-amd64.tar.gz
```

Remova uma instalação de usuário com:

```sh
./packaging/linux/install.sh --uninstall
```

A GUI Linux roda sem root, portanto Wayland, o D-Bus da sessão e a bandeja funcionam no ambiente do usuário. O TUN, as rotas e o autostart systemd são elevados sob demanda por um `--linux-helper` validado através do `pkexec`. É necessário um agente Polkit gráfico para o pedido, como `polkit-gnome` ou `lxqt-policykit`. A bandeja do sistema também precisa da biblioteca de runtime `libayatana-appindicator`; o pacote Arch já declara essa dependência. No Debian/Ubuntu, instale o pacote equivalente da distribuição antes de executar o aplicativo.

### Arch Linux / AUR

Para compilar o pacote Arch incluído no repositório:

```sh
git clone https://github.com/SoulBreathe/Diver-Down.git
cd Diver-Down/packaging/aur
makepkg -si
```

### NixOS / Nix Flakes

Execute diretamente a versão empacotada mais recente ou instale-a no perfil do usuário:

```sh
nix run github:SoulBreathe/Diver-Down
nix profile install github:SoulBreathe/Diver-Down
```

Para uma configuração declarativa com NixOS ou Home Manager, adicione a entrada do flake e inclua o pacote em `environment.systemPackages` ou `home.packages`:

```nix
inputs.diver-down = {
  url = "github:SoulBreathe/Diver-Down";
  inputs.nixpkgs.follows = "nixpkgs";
};

inputs.diver-down.packages.${pkgs.system}.default
```

Na primeira configuração, selecione um arquivo `.conf` do WireGuard. O Diver Down baixa o sing-box e prepara a configuração como o usuário da sessão; depois, o helper privilegiado cria o TUN e inicia o túnel após a autenticação. Os dados de runtime do Linux ficam em `~/.local/share/diver-down`, com ownership do usuário.

## Compilação a partir do código

É necessária uma toolchain Rust estável atualizada e as bibliotecas nativas GTK/X11/Wayland exigidas pelo `eframe` e pelo seletor de arquivos. No Debian/Ubuntu:

```sh
sudo apt install libgtk-3-dev libxcb1-dev libxkbcommon-dev
cargo build --release --locked
```

A compilação no Windows exige a toolchain Windows. O Inno Setup só é necessário para gerar o instalador.

## Estrutura do projeto

```text
src/
  main.rs                 Ponto de entrada, elevação, modo headless e GUI
  config.rs               Leitura WireGuard e geração da configuração sing-box
  profiles.rs             Gerenciamento dos perfis VPN salvos
  tunnel.rs               Ciclo de vida, migração e monitor de saúde do túnel
  singbox.rs              Download, validação SHA-256 e supervisão do processo
  gui/
    mod.rs                Aplicação eframe principal e seção de diagnósticos
    state.rs              Estado da aplicação e textura do ícone
    telemetry.rs          Telemetria TUN, processos, endpoint e latência
    theme.rs              Cores e configuração visual do egui
    tray.rs               Ícone, thread de eventos e ações da bandeja
    workers.rs            Workers de instalação e perfis
    diagnostics.rs        Coleta, destaque e exportação de logs
    widgets/
      mod.rs              Módulos dos widgets de UI
      config.rs            Controles de perfil e inicialização automática
      header.rs            Cabeçalho, ícone oficial e split-button de clientes
      status.rs            Cartões do túnel, métricas e telemetria
      toggle.rs            Widget de alternância personalizado
  platform/
    mod.rs                Abstração multiplataforma
    windows.rs            UAC, ACLs, clientes, tarefas agendadas e APIs de rede
    linux.rs              helper pkexec, systemd, clientes e rotas
packaging/
  linux/                  Arquivo desktop, ícone e script de instalação
  aur/PKGBUILD            Definição do pacote Arch Linux
  appimage/build.sh       Script de geração do AppImage
  windows/*.iss           Script do instalador Inno Setup
assets/icon.ico           Ícone Windows multi-resolução do executável
```

## Limitações conhecidas

- O roteamento é baseado no nome do processo; todas as instâncias correspondentes de um cliente são selecionadas.
- No Linux, `stack=system` pode fazer tráfego não selecionado aparecer na TUN durante a classificação antes de sair pelo outbound `direct`.
- A API Clash local fica somente no loopback, mas não possui `secret`; outro processo local pode consultar ou alterar a API exposta. Uma colisão na porta `127.0.0.1:19090` pode impedir o sing-box de iniciar.
- O executável Windows ainda não possui assinatura de código, portanto o SmartScreen pode exibir um alerta.
- O empacotamento Flatpak não é suportado: o aplicativo precisa de acesso ao Polkit do host e de um adaptador TUN do sistema. Alguns ambientes Snap truncam nomes de processos Linux no limite de 15 caracteres do campo `comm` do kernel.

## Contribuindo

Issues e pull requests são bem-vindos. Alterações que afetem APIs Windows, roteamento por processo ou limites de privilégio devem ser testadas em sessões reais de Windows e Linux.

## Licença

MIT.
