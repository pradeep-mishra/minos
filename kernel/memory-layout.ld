/*
 * Where each part of the kernel goes in memory. This is a "linker script": the linker, which joins
 * the compiled pieces into one program, follows it.
 *
 * The first address is KERNEL_LOWEST_ADDRESS in shared/src/handover.rs. Every part starts on a page
 * of its own, because protection works by whole pages: code can be run but not written, data can
 * be written but not run.
 */

/* The kernel's first function ("entry point"). */
ENTRY(start_kernel)

/* The parts the bootloader puts in memory ("segments", listed in the file's "program headers"). */
PHDRS
{
    constants PT_LOAD FLAGS(4); /* read */
    code      PT_LOAD FLAGS(5); /* read and run */
    data      PT_LOAD FLAGS(6); /* read and write */
}

/* What the compiler made ("sections", with their usual names), and which part each goes to. */
SECTIONS
{
    . = 0xffffffff80000000;

    .rodata : { *(.rodata .rodata.*) } :constants

    . = ALIGN(4096);
    .text : { *(.text .text.*) } :code

    . = ALIGN(4096);
    .data : { *(.data .data.*) } :data
    /* Data that starts as zero. It takes memory, but no room in the file. */
    .bss : { *(.bss .bss.*) *(COMMON) } :data

    /DISCARD/ : { *(.eh_frame .eh_frame.* .eh_frame_hdr .comment .note .note.*) }
}
