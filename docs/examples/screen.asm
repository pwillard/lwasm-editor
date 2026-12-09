; SCREEN.ASM - included by HELLO.ASM

cls	LDX	#SCREEN
	LDD	#BLANK*256+BLANK	two blanks at a time
next@	STD	,X++
	CMPX	#SCREEN+512
	BLO	next@
	RTS
