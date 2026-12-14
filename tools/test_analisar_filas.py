import io
import unittest

from analisar_filas import HEADER, analisar


def linha(evento, **campos):
    return ",".join([evento, *(str(campos.get(k, 0)) for k in HEADER[1:])])


def captura(*eventos):
    return analisar(io.StringIO("\n".join([",".join(HEADER), *eventos])))


# A ordem do arquivo segue os buffers das threads, não a ordem temporal.
CASO = [
    linha("send", host=81, card=93, cpu_ns=12_000_000, x=2),
    linha("send", host=81, card=93, cpu_ns=10_000_000, x=1),
    linha("run", list=10, host=81, y=1, z=1),
    linha("run", list=11, host=81, y=2, z=1),
    linha("execute", call=15, cpu_ns=8_000_000),
    linha("part", list=10, call=15, z=1),
    linha("part", list=11, call=15, y=1, z=1),
    linha("cut_wait", list=10, x=11, cpu_ns=3_000_000),
    linha("close", list=11, x=1_000_000, cpu_ns=7_000_000, y=130),
    linha("gap", card=93, x=200, y=30, z=100_000, w=2),
    linha("inside", card=93, y=400, z=100_000),
    linha("unknown", card=93, x=300, z=100_000),
]


class TesteFilas(unittest.TestCase):
    def test_corte_retencao_e_preludio(self):
        [r], contagem = captura(*CASO)
        self.assertEqual((r["ultima"], r["retida"], r["comandos"]), (11, 1, 130))
        self.assertEqual((r["producao_ms"], r["entrega_ms"]), (6, 1))
        self.assertEqual((r["preparo_ms"], r["ate_ultima_ms"]), (2, 4))
        self.assertEqual((r["pendente_ms"], r["enviado_ms"], r["esperas"]), (2, 0.3, "2"))
        self.assertEqual((contagem["inside"], contagem["unknown"]), (1, 1))

    def test_reapresentacao_e_ids_ambiguos(self):
        self.assertFalse(captura(*CASO, linha("part", list=10, call=17))[0])
        self.assertFalse(captura(*CASO, linha("send", host=82, card=93))[0])

    def test_sem_marca_ou_frequencia(self):
        self.assertFalse(captura(*CASO[:-3])[0])
        self.assertFalse(captura(*CASO[:-3], linha("gap", card=93, x=100))[0])

    def test_perda_e_fechamento_ausente(self):
        with self.assertRaisesRegex(ValueError, "16 eventos perdidos em 2 blocos"):
            captura(*CASO, linha("lost", x=10), linha("reset", list=12), linha("lost", tid=8, x=6))
        self.assertFalse(captura(*(s for s in CASO if not s.startswith("close,")))[0])

    def test_reset_gera_nova_identidade(self):
        [r], _ = captura(*CASO, linha("reset", list=12), linha("close", list=12, cpu_ns=20_000_000))
        self.assertEqual(r["ultima"], 11)


if __name__ == "__main__":
    unittest.main()
