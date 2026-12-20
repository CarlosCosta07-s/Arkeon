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


## Resultado da auditoria Linux (16/12/2026)

Na execução de CI mais recente que concluiu os passos Linux, o relatório observou:

- `main_upstream.o`: 63 referências indefinidas diretas; 37 resolvidas por outros membros do archive Platinum e 26 externas à biblioteca.
- Foram inspecionados 15 arquivos estáticos/rlibs do workspace; 25 das referências externas diretas tinham um export com o mesmo nome em outro archive/rlib Arkeon.
- A lista de 3 referências diretas sem definição em archives/rlibs do workspace foi `_GLOBAL_OFFSET_TABLE_`, `__stack_chk_fail` e `abort`. A primeira é metadado de relocação PIC; as duas últimas são símbolos do runtime C do host e não são implementações Nitro do jogo.
- No grafo de relocações diretas alcançável a partir de `NitroMain` dentro desse objeto, foram encontradas 13 funções internas e 62 referências externas: 37 definidas em outros membros do archive Platinum, 25 com exports em outros archives/rlibs do workspace e duas sem provider no workspace (`__stack_chk_fail` e `abort`).

As 25 correspondências de nome em outros crates são apenas resolução nominal de símbolo. Não provam por si só que ABI, assinatura, ownership, pré-condições, ordem de inicialização e bindings correspondem ao contrato Nitro esperado. O grafo não percorre chamadas indiretas, tabelas de callbacks, ponteiros de função nem dependências transitivas dos objetos chamados. Portanto, estes números melhoram a classificação do primeiro objeto; não são uma closure de link completa.

A auditoria parcial separada de `game_opening` continua reportando 407 símbolos indefinidos após resolver os arquivos C locais e sem providers C em `arkeon-ds-sdk-compat`. Essa contagem abrange os membros auditados do overlay, não equivale ao conjunto de chamadas efetivamente percorrido por `NitroMain` e não deve ser somada à auditoria do objeto de entrada.
