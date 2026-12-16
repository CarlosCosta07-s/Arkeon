# Auditoria do símbolo de entrada NitroMain

O Arkeon compila a unidade host de `main.c` e mantém `NitroMain` dentro do arquivo estático nativo de Platinum. Isso não significa que o executável host já possa ligar a unidade: suas referências transitivas ainda incluem serviços de sistema, SaveData e callbacks de aplicações/overlays que estão em implementação.

## Verificação usada pela CI

No Linux, após compilar o workspace, a CI executa:

```sh
bash scripts/audit_nitromain_symbols.sh
```

O script extrai o membro `main_upstream*.o` de `libarkeon_pokeplatinum.a`, verifica a presença do símbolo raiz `NitroMain` e inspeciona as relocações alcançáveis a partir dele. Ele classifica referências que já encontram definição nos arquivos estáticos/rlibs do workspace e as que ainda não têm provider.

A auditoria não liga nem executa NitroMain, não segue ponteiros de função/callbacks externos e não comprova o boot.

## Por que não existe um probe de link executável na CI

Um executável que referencie diretamente `NitroMain` força o linker a extrair a unidade original do arquivo estático. Isso também expõe todas as referências que essa unidade faz ao sistema e às aplicações. Hoje a closure ainda está incompleta; fazer o teste passar exigiria stubs ou esconder símbolos não resolvidos, o que daria um resultado enganoso.

Por esse motivo, o alvo anterior `arkeon-nitromain-link-probe` foi removido. A CI verifica a presença do símbolo no objeto e mantém a closure de link como trabalho pendente, em vez de tratar uma ligação incompleta como um requisito já satisfeito.

## Critério de leitura

- Símbolo encontrado: a unidade host que exporta `NitroMain` foi compilada e está no arquivo estático.
- Referências sem provider: dependências reais ainda precisam ser implementadas e testadas.
- Link de um executável completo: só será considerado concluído quando a closure necessária ao boot PC estiver ligada sem stubs falsos.
- Primeiro boot: somente estará concluído quando NitroMain for executado na sessão persistente, o loop OS/IRQ acordar corretamente e a tela de abertura/título produzir frames reais.
