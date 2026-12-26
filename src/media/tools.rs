//! Running ffmpeg and ffprobe: where they are, how they start, and how much memory there is.
use crate::media::inside;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

/// ffmpeg next to our exe wins over the one on PATH
pub fn tool(name: &str) -> Command {
    static DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| Some(std::env::current_exe().ok()?.parent()?.to_path_buf()));
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let near = DIR.as_ref().map(|d| d.join(&file)).filter(|p| p.is_file());
    let mut c = Command::new(near.unwrap_or_else(|| file.into()));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c
}

pub fn ffmpeg() -> Command {
    let mut c = tool("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    c
}

/// The same program, but everything else on the computer goes first.
pub fn gentle(mut c: Command) -> Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x4000); // no console window, below normal priority
    #[cfg(not(windows))]
    {
        let mut nice = Command::new("nice");
        nice.args(["-n", "10"]).arg(c.get_program()).args(c.get_args());
        c = nice;
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    }
    c
}

/// Bytes of memory in this computer. One that does not say counts as a large one.
pub fn memory() -> u64 {
    static ALL: LazyLock<u64> = LazyLock::new(|| found("MemTotal:", 1).filter(|b| *b > 0).unwrap_or(16 << 30));
    *ALL
}

/// Bytes that programs can still take right now, None when the system does not say. RUSTCUT_FREE in MB for a debug build.
pub fn free_memory() -> Option<u64> {
    if cfg!(debug_assertions)
        && let Some(mb) = std::env::var("RUSTCUT_FREE").ok().and_then(|v| v.parse::<u64>().ok())
    {
        return Some(mb << 20);
    }
    if cfg!(target_os = "macos") { None } else { found("MemAvailable:", 2) }
}

#[cfg(windows)]
fn found(_: &str, place: usize) -> Option<u64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(all: *mut [u64; 8]) -> i32;
    }
    // its size and the load in the first eight bytes, then what there is, then what is free
    let mut all = [0u64; 8];
    all[0] = size_of_val(&all) as u64;
    // SAFETY: MEMORYSTATUSEX is these 64 bytes, and it is told their number
    (unsafe { GlobalMemoryStatusEx(&mut all) } != 0).then_some(all[place])
}
#[cfg(target_os = "macos")]
fn found(_: &str, _: usize) -> Option<u64> {
    let out = Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn found(name: &str, _: usize) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix(name))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
}

/// How many bytes of pictures that were shown stay, so that going back a little is quick: 512 MB, half of it with 8 GB of memory.
pub fn room_for_pictures(memory: u64) -> usize {
    (memory / 28).clamp(128 << 20, 512 << 20) as usize
}

#[test]
fn a_small_computer_keeps_fewer_pictures() {
    println!("this one has {:.1} GB", memory() as f64 / 1e9);
    assert!((1 << 28..1 << 50).contains(&memory()));
    assert!(free_memory().is_none_or(|b| b > 0 && b < memory()));
    let of = |gb: f64| room_for_pictures((gb * (1u64 << 30) as f64) as u64) >> 20;
    assert_eq!((of(2.0), of(16.0), of(15.2), of(64.0)), (128, 512, 512, 512));
    assert!((256..300).contains(&of(7.7)));
}

/// `file:` keeps a project from pointing ffmpeg at a url or another protocol
pub fn input(path: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}

/// Every kind of file that is one by itself, by its names in `ffmpeg -demuxers`. Lists of other files, scripts and devices are missing.
const KINDS: &str = "3dostr,3g2,3gp,4xm,aa,aac,aax,ac3,ac4,ace,acm,act,adf,adp,ads,adx,aea,afc,aiff,aix,alaw,alias_pix,alp,\
    amr,amrnb,amrwb,anm,apac,apc,ape,apm,apng,aptx,aptx_hd,apv,aqtitle,argo_asf,argo_brp,argo_cvg,asf,asf_o,ass,\
    ast,astc,au,av1,avi,avr,avs2,avs3,bethsoftvid,bfi,bfstm,bin,bink,binka,bit,bitpacked,bmp_pipe,bmv,boa,bonk,\
    brender_pix,brstm,c93,caf,cavsvideo,cdg,cdxl,cine,codec2,codec2raw,cri_pipe,data,daud,dcstr,dds_pipe,derf,dfa,\
    dfpwm,dhav,dirac,dnxhd,dpx_pipe,dsf,dsicin,dss,dts,dtshd,dv,dvbsub,dvbtxt,dxa,ea,ea_cdata,eac3,epaf,evc,\
    exr_pipe,f32be,f32le,f64be,f64le,ffmetadata,film_cpk,filmstrip,fits,flac,flic,flv,frm,fsb,fwse,g722,g723_1,\
    g726,g726le,g728,g729,gdv,gem_pipe,genh,gif,gif_pipe,gsm,gxf,h261,h263,h264,hca,hcom,hdr_pipe,hevc,hnm,\
    hxvs,iamf,ico,idcin,idf,iff,ifv,ilbc,image2,image2pipe,ingenient,ipmovie,ipu,ircam,iss,iv8,ivf,ivr,j2k_pipe,\
    jacosub,jpeg_mpf,jpeg_pipe,jpegls_pipe,jpegxl_anim,jpegxl_pipe,jpegxs_pipe,jv,ktx,kux,kvag,laf,lc3,libgme,\
    libopenmpt,live_flv,lmlm4,loas,lrc,luodat,lvf,lxf,m4a,m4v,matroska,mca,mcc,mgsts,microdvd,mj2,mjpeg,\
    mjpeg_2000,mlp,mlv,mm,mmf,mods,moflex,mov,mp3,mp4,mpc,mpc8,mpeg,mpegts,mpegtsraw,mpegvideo,mpjpeg,mpl2,\
    mpsub,msf,msnwctcp,msp,mtaf,mtv,mulaw,musx,mv,mvi,mvr,mxf,mxg,nc,nistsphere,nsp,nsv,nut,nuv,obu,ogg,oma,\
    osq,paf,pam_pipe,pbm_pipe,pcx_pipe,pdv,pfm_pipe,pgm_pipe,pgmyuv_pipe,pgx_pipe,phm_pipe,photocd_pipe,pictor_pipe,\
    pjs,pmp,png_pipe,pp_bnk,ppm_pipe,psd_pipe,psxstr,pva,pvf,qcp,qdraw_pipe,qoa,qoi_pipe,r3d,rawvideo,rcwt,\
    realtext,redspark,rka,rl2,rm,roq,rpl,rsd,rso,rw2_pipe,s16be,s16le,s24be,s24le,s32be,s32le,s337m,s8,sami,\
    sbc,sbg,scc,scd,sdns,sdr2,sds,sdx,ser,sga,sgi_pipe,shn,siff,simbiosis_imx,sln,smjpeg,smk,smush,sol,sox,\
    spdif,srt,stl,subviewer,subviewer1,sunrast_pipe,sup,svag,svg_pipe,svs,swf,tak,tedcaptions,thp,tiertexseq,\
    tiff_pipe,tmv,truehd,tta,tty,txd,ty,u16be,u16le,u24be,u24le,u32be,u32le,u8,usm,v210,v210x,vag,vbn_pipe,vc1,\
    vc1test,vidc,vividas,vivo,vmd,vobsub,voc,vpk,vplayer,vqf,vvc,w64,wady,wav,wavarc,wc3movie,webm,webp_anim,\
    webp_pipe,webvtt,wsaud,wsd,wsvqa,wtv,wv,wve,xa,xbin,xbm_pipe,xmd,xmv,xpm_pipe,xvag,xwd_pipe,xwma,yop,\
    yuv4mpegpipe";
#[cfg(test)]
const OTHERS: [&str; 31] = [
    "alsa",
    "avs",
    "concat",
    "dash",
    "fbdev",
    "hls",
    "iec61883",
    "imf",
    "jack",
    "kmsgrab",
    "lavfi",
    "libcdio",
    "libdc1394",
    "openal",
    "oss",
    "pulse",
    "rtp",
    "rtsp",
    "sap",
    "sdp",
    "sndio",
    "v4l2",
    "video4linux2",
    "x11grab",
    "xcbgrab",
    "webm_dash_manifest",
    "dshow",
    "gdigrab",
    "vfwcap",
    "avfoundation",
    "decklink",
];

/// How to open a file, for ffmpeg and ffprobe. A picture called "100%d.png" would be looked for as "1001.png" and so on.
pub fn open(c: &mut Command, path: &Path) {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let picture = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "tga"].contains(&ext.as_str());
    if picture && path.file_name().is_some_and(|n| n.to_string_lossy().contains('%')) {
        c.args(["-f", "image2", "-pattern_type", "none"]);
    }
    c.args(["-format_whitelist", KINDS, "-i"]).arg(input(path));
}

#[test]
fn every_kind_of_file_is_known() {
    let out = tool("ffmpeg").args(["-hide_banner", "-demuxers"]).stdout(Stdio::piped()).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let words = |l: &str| l.split_whitespace().map(str::to_string).collect::<Vec<_>>();
    let known: Vec<&str> = KINDS.split(',').chain(OTHERS).collect();
    let all = text.lines().map(words).filter(|w| w.len() > 2 && w[0] == "D" && w[1] != "=");
    let new: Vec<_> =
        all.map(|w| if w[1] == "d" { w[2].clone() } else { w[1].clone() }).filter(|n| !n.split(',').any(|n| known.contains(&n))).collect();
    assert!(new.is_empty(), "{new:?}: add them to one of the two lists");
}

/// hand the picture of the file that was opened last through these filters
pub(super) fn filter(c: &mut Command, path: &Path, filters: &str) {
    match inside(path).grid {
        Some(g) => c.args(["-filter_complex", &format!("[0:g:{}]{filters}", g.group)]),
        None => c.args(["-map", "0:V:0", "-vf", filters]),
    };
    c.args(["-fps_mode", "passthrough"]);
}
