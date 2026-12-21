# Validação local com uma ROM de Pokémon Platinum

Este repositório não armazena ROMs, arquivos extraídos do jogo, firmware ou saves. Os testes abaixo recebem uma cópia local pelo caminho configurado no ambiente e mantêm os dados somente em memória.

## Configuração

Linux/macOS:

```sh
export ARKEON_PLATINUM_ROM="/caminho/local/Pokemon Platinum.nds"
cargo test -p arkeon-cartridge --test local_platinum_overlay -- --ignored --nocapture
cargo test -p arkeon-renderer --test local_platinum_bta -- --ignored --nocapture
```

Windows PowerShell:

```powershell
$env:ARKEON_PLATINUM_ROM = "C:\\Roms\\Pokemon Platinum.nds"
cargo test -p arkeon-cartridge --test local_platinum_overlay -- --ignored --nocapture
cargo test -p arkeon-renderer --test local_platinum_bta -- --ignored --nocapture
```

Os dois testes são ignorados no CI padrão porque dependem de um arquivo local que não deve ser enviado ao GitHub Actions.

## O que os testes cobrem

- `local_platinum_overlay`: abre NitroFS, encontra o overlay ARM9 77, lê seu payload FAT, executa BLZ somente quando a flag indicar compressão e valida tamanho de imagem, BSS e faixa de inicializador estático. Isso não mapeia o overlay na memória de execução nem executa o inicializador.
- `local_platinum_bta`: percorre os NARCs nomeados no NitroFS, identifica membros BTA0, valida todas as animações SRT e amostra cada trilha de material em todos os frames. O teste valida o parser e avaliador Rust; não executa o adaptador NNS/GX C nem comprova que um material foi desenhado na tela.

## Observações da imagem local USA Rev. 1 usada para preparar os testes

A inspeção estrutural desta imagem encontrou o título `POKEMON PL`, código `CPUE` e tamanho de 128 MiB. O NitroFS contém 215 arquivos NARC nomeados. A tabela ARM9 tem 122 registros. O overlay 77 está presente como payload não comprimido de 27.776 bytes, destinado a `0x021D0D80`; a região de inicialização estática indicada pela tabela é `0x021D7994..0x021D7998`. Esses metadados permitem exercitar o leitor real sem incluir o payload do jogo no repositório.

Também foram localizados 98 membros BTA0 distribuídos por 11 arquivos NARC. Dois membros BTA0 estão em `demo/title/titledemo.narc`. Essa contagem é uma inspeção dos contêineres da imagem, não o resultado de execução do novo teste Rust. O teste local registra quantos recursos, animações, trilhas, amostras e modos de matriz foram aceitos pelo parser.

## Próximo bloqueio

Depois de executar esses testes com a mesma ROM, o próximo passo gráfico é validar o pareamento dos nomes de materiais BTA com os materiais dos modelos NSBMD correspondentes e exercitar o ciclo C de criação/aplicação/liberação do objeto NNS. Em paralelo, o overlay 77 ainda precisa ter sua closure de dependências, ABI e contexto de execução fechada antes de ser registrado no loader. A validação de payload aqui não significa que `game_opening` ou `NitroMain` já executem.
