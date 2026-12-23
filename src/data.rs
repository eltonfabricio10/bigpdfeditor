//! Data de hoje sem crate de calendário: converte o relógio do
//! sistema (segundos desde 1970) com deslocamento em minutos.
//! `hoje` usa o fuso local do sistema.

/// (ano, mês, dia) a partir de segundos Unix + deslocamento em minutos.
pub fn data_de(segundos_unix: i64, deslocamento_min: i64) -> (i64, u32, u32) {
    let dias = (segundos_unix + deslocamento_min * 60).div_euclid(86_400);
    // Algoritmo civil de Howard Hinnant.
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let ano = if mes <= 2 { y + 1 } else { y };
    (ano, mes, dia)
}

pub fn formatar(segundos_unix: i64, deslocamento_min: i64, formato: &str) -> String {
    let (ano, mes, dia) = data_de(segundos_unix, deslocamento_min);
    // Tokens aceitos: aaaa/yyyy/jjjj (ano), aa (ano curto),
    // mm (mês) e dd/tt/gg/jj (dia, conforme o idioma).
    let ano4 = format!("{ano:04}");
    let dia2 = format!("{dia:02}");
    formato
        .replace("aaaa", &ano4)
        .replace("yyyy", &ano4)
        .replace("jjjj", &ano4)
        .replace("dd", &dia2)
        .replace("tt", &dia2)
        .replace("gg", &dia2)
        .replace("jj", &dia2)
        .replace("mm", &format!("{mes:02}"))
        .replace("aa", &format!("{:02}", ano.rem_euclid(100)))
}

pub fn hoje(formato: &str) -> String {
    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    formatar(agora, deslocamento_local_min(agora), formato)
}

/// Deslocamento do fuso local em minutos, via `localtime_r` do
/// sistema (respeita TZ e o fuso da máquina, qualquer idioma).
/// Sem libc respondendo, cai pra America/Sao_Paulo (-180).
fn deslocamento_local_min(segundos_unix: i64) -> i64 {
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: i64,
        tm_zone: *const std::ffi::c_char,
    }
    unsafe extern "C" {
        fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
    }
    let mut tm = Tm {
        tm_sec: 0,
        tm_min: 0,
        tm_hour: 0,
        tm_mday: 0,
        tm_mon: 0,
        tm_year: 0,
        tm_wday: 0,
        tm_yday: 0,
        tm_isdst: 0,
        tm_gmtoff: 0,
        tm_zone: std::ptr::null(),
    };
    let resultado = unsafe { localtime_r(&segundos_unix, &mut tm) };
    if resultado.is_null() {
        -180
    } else {
        tm.tm_gmtoff / 60
    }
}
