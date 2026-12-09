; HELLO.ASM - sample program for the LWASM Editor User Guide
; Clears the CoCo text screen, prints a message, returns to BASIC.

CHROUT	EQU	$A002		ROM vector: print the character in A
SCREEN	EQU	$0400		start of the 32 x 16 text screen
BLANK	EQU	$60		green blank on the text screen

	ORG	$3F00
start	JSR	cls		clear the screen
	LDX	#message	point at the text
loop@	LDA	,X+		next character
	BEQ	done@		zero ends the text
	JSR	[CHROUT]	print it
	BRA	loop@
done@	RTS

message	FCC	/HELLO FROM LWASM/
	FCB	13,0		carriage return, end of text

	INCLUDE	screen.asm

	END	start
