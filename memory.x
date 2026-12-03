MEMORY
{
  /* NOTE 1 K = 1 KiBi = 1024 bytes */
  /* STM32C5A3CG: 1 MB flash (2 x 512K banks), 256K RAM (SRAM1 + SRAM2) */

  /* The factory TinyUF2 bootloader occupies 0x08000000..0x08008000 and is
     write-protected (WRP option bytes), so SWD flashing there silently fails.
     Link after it: the bootloader jumps to the application at 0x08008000. */
  FLASH : ORIGIN = 0x08008000, LENGTH = 992K
  RAM : ORIGIN = 0x20000000, LENGTH = 256K
}
