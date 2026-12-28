# Launcher RP

Launcher desktop nativo em Rust para Windows, com interface de fila FiveM, identificador local aleatório, instalador `.exe` e verificação de novas versões pelo GitHub Releases. O nome “Launcher RP” é provisório. A autenticação Discord ainda não está integrada.

## Rodar no desenvolvimento

Requer Rust 1.95 ou superior e Node.js 20 ou superior.

```powershell
$env:API_SECRET = "uma-chave-longa-e-aleatoria"
node server.js
```

Em outro terminal:

```powershell
cargo run
```

O app usa por padrão a API `http://127.0.0.1:3000` e conecta ao endereço FiveM `127.0.0.1:30120`. Para trocar, defina `QUEUE_API_URL` e `FIVEM_SERVER` antes de iniciar o app.

## Gerar instalador local

Instale o Inno Setup 6 e rode no PowerShell:

```powershell
.\scripts\build-installer.ps1 -Repository "dono/repositorio"
```

O instalador sai em `dist/LauncherRP-Setup.exe`. O script também cria `dist/latest.json`, com o SHA-256 usado pelo launcher para conferir o instalador baixado. O endereço padrão do manifesto é `https://github.com/dono/repositorio/releases/latest/download/latest.json`.

## Publicar uma versão e atualizações

1. Atualize a versão em `Cargo.toml` (exemplo: `0.1.0` para `0.2.0`).
2. Faça push de uma tag igual à versão, com prefixo `v`:

```powershell
git tag v0.2.0
git push origin v0.2.0
```

3. A action `.github/workflows/release.yml` compila o app Windows, gera o instalador e publica o instalador, o executável portátil e o manifesto na GitHub Release.
4. O launcher baixa o executável atualizado, confere o SHA-256, inicia a nova versão a partir da pasta do usuário e fecha a versão antiga. O instalador continua disponível para a primeira instalação.

O primeiro build deve ser publicado antes de a verificação de atualizações encontrar uma versão. O repositório GitHub precisa permitir Releases e Actions.

## Ligar ao servidor FiveM

Copie `fivem-resource` para os recursos do servidor e adicione ao `server.cfg`:

```cfg
set queue_api_url "https://seu-dominio"
set queue_api_secret "a-mesma-chave-longa-e-aleatoria"
ensure queue_launcher
```

Hospede a API Node com HTTPS. Configure `QUEUE_API_URL` no app para essa API e `FIVEM_SERVER` para o endpoint FiveM. Não exponha o segredo da API no aplicativo.

## Identificador local do dispositivo

O launcher cria um UUID aleatório e o guarda em `%LOCALAPPDATA%\\LauncherRP\\device-id.txt`. Esse valor não é derivado do hardware e, nesta etapa, não é enviado à API nem usado para fila, autenticação ou punições. A interface informa que o identificador permanece local. Qualquer associação com conta ou envio ao servidor depende de consentimento e de uma implementação futura no backend.

## Autenticação Discord

A autenticação Discord está pausada e ainda não faz parte do launcher. Quando for retomada, configure OAuth com um backend HTTPS; não coloque o segredo OAuth dentro do aplicativo.

## Antes de abrir ao público

A fila atual fica em memória; use Redis ou um banco de dados para produção e múltiplas instâncias. Para uma distribuição pública confiável, assine o instalador e configure a identidade do editor.
