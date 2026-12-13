#![no_std]
#![feature(asm_experimental_arch)]

const NORMAL_LAUNCH: u16 = 0;
const APP_STOP_EVENT: u16 = 22;

// Palm OS 3's packed event structure; this app only reads the event type.
#[repr(C, align(2))]
struct EventType([u8; 24]);

impl EventType {
    fn is_app_stop(&self) -> bool {
        u16::from_be_bytes([self.0[0], self.0[1]]) == APP_STOP_EVENT
    }
}

#[cfg(target_arch = "m68k")]
core::arch::global_asm!(
    ".section .text.palm_os_traps,\"ax\",@progbits",
    ".p2align 1",
    // Palm traps expect argument 1 at SP, so copy arguments below the JSR return address.
    ".globl palm_rs_win_draw_chars",
    ".type palm_rs_win_draw_chars,@function",
    "palm_rs_win_draw_chars:",
    "move.w 18(%sp), -(%sp)",
    "move.w 16(%sp), -(%sp)",
    "move.w 14(%sp), -(%sp)",
    "move.l 10(%sp), -(%sp)",
    "trap #15",
    ".short 0xA220",
    "adda.l #10, %sp",
    "rts",
    ".size palm_rs_win_draw_chars, .-palm_rs_win_draw_chars",
    ".globl palm_rs_evt_get_event",
    ".type palm_rs_evt_get_event,@function",
    "palm_rs_evt_get_event:",
    "move.l 8(%sp), -(%sp)",
    "move.l 8(%sp), -(%sp)",
    "trap #15",
    ".short 0xA11D",
    "adda.l #8, %sp",
    "rts",
    ".size palm_rs_evt_get_event, .-palm_rs_evt_get_event",
    ".globl palm_rs_sys_handle_event",
    ".type palm_rs_sys_handle_event,@function",
    "palm_rs_sys_handle_event:",
    "move.l 4(%sp), -(%sp)",
    "trap #15",
    ".short 0xA0A9",
    "adda.l #4, %sp",
    "rts",
    ".size palm_rs_sys_handle_event, .-palm_rs_sys_handle_event",
    ".globl palm_rs_sys_app_startup",
    ".type palm_rs_sys_app_startup,@function",
    "palm_rs_sys_app_startup:",
    "move.l 12(%sp), -(%sp)",
    "move.l 12(%sp), -(%sp)",
    "move.l 12(%sp), -(%sp)",
    "trap #15",
    ".short 0xA08F",
    "adda.l #12, %sp",
    "rts",
    ".size palm_rs_sys_app_startup, .-palm_rs_sys_app_startup",
    ".globl palm_rs_sys_app_exit",
    ".type palm_rs_sys_app_exit,@function",
    "palm_rs_sys_app_exit:",
    "move.l 12(%sp), -(%sp)",
    "move.l 12(%sp), -(%sp)",
    "move.l 12(%sp), -(%sp)",
    "trap #15",
    ".short 0xA090",
    "adda.l #12, %sp",
    "rts",
    ".size palm_rs_sys_app_exit, .-palm_rs_sys_app_exit",
    ".globl start",
    ".type start,@function",
    "start:",
    "suba.l #32, %sp",
    "move.l #0, (12,%sp)",
    "move.l #0, (16,%sp)",
    "move.l #0, (20,%sp)",
    "lea (12,%sp), %a0",
    "move.l %a0, (%sp)",
    "lea (16,%sp), %a0",
    "move.l %a0, (4,%sp)",
    "lea (20,%sp), %a0",
    "move.l %a0, (8,%sp)",
    "jsr (palm_rs_sys_app_startup@PLT,%pc)",
    "cmpi.w #0, %d0",
    "bne 5f",
    // Palm OS 3.0 SysAppInfoType prefix: cmd, cmdPBP, launchFlags at offsets 0, 2, 6.
    "move.l (12,%sp), %d1",
    "cmpi.l #0, %d1",
    "beq 2f",
    "move.l %d1, %a0",
    "moveq #0, %d0",
    "move.w (%a0), %d0",
    "move.l %d0, (%sp)",
    "move.l (2,%a0), %d1",
    "move.l %d1, (4,%sp)",
    "moveq #0, %d2",
    "move.w (6,%a0), %d2",
    "move.l %d2, (8,%sp)",
    "jsr (PilotMain@PLT,%pc)",
    "move.l %d0, (24,%sp)",
    "move.l (12,%sp), (%sp)",
    "move.l (16,%sp), (4,%sp)",
    "move.l (20,%sp), (8,%sp)",
    "jsr (palm_rs_sys_app_exit@PLT,%pc)",
    "cmpi.w #0, %d0",
    "beq 3f",
    "ext.l %d0",
    "bra 4f",
    "3:",
    "move.l (24,%sp), %d0",
    "bra 4f",
    "2:",
    "move.l #-1, %d0",
    "bra 4f",
    "5:",
    "ext.l %d0",
    "bra 4f",
    "4:",
    "adda.l #32, %sp",
    "rts",
    ".size start, .-start",
);

#[cfg(target_arch = "m68k")]
unsafe extern "C" {
    fn palm_rs_win_draw_chars(chars: *const u8, len: i16, x: i16, y: i16);
    fn palm_rs_evt_get_event(event: *mut EventType, timeout: i32);
    fn palm_rs_sys_handle_event(event: *const EventType) -> u8;
}

#[cfg(target_arch = "m68k")]
#[unsafe(no_mangle)]
pub extern "C" fn PilotMain(cmd: u16, _cmd_pbp: *mut core::ffi::c_void, _launch_flags: u16) -> u32 {
    if cmd != NORMAL_LAUNCH {
        return 0;
    }

    let message = b"Hello, world!";
    let mut event = EventType([0; 24]);

    unsafe {
        palm_rs_win_draw_chars(message.as_ptr(), message.len() as i16, 55, 74);

        loop {
            palm_rs_evt_get_event(&mut event, -1);
            palm_rs_sys_handle_event(&event);
            if event.is_app_stop() {
                break;
            }
        }
    }

    0
}

#[unsafe(no_mangle)]
pub extern "C" fn palm_rs_codegen_probe(left: u32, right: u32) -> u32 {
    left.wrapping_add(right)
}

#[unsafe(no_mangle)]
pub extern "C" fn palm_rs_division_probe(dividend: u32, divisor: u32) -> u32 {
    if divisor == 0 { 0 } else { dividend / divisor }
}
