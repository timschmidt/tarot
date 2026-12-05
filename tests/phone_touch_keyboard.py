"""Touch the shared English keyboard without injecting text or recording keys.

Coordinates are measured on a 360x720 logical layout with a 240-unit keyboard,
then moved to the actual layout: the keys keep their height and their distance
from the bottom edge, and share the width inside fixed 5-unit margins.
Keep this helper free of reports: callers may supply real credentials in memory.
"""

LETTERS=('qwertyuiop','asdfghjkl','zxcvbnm')
SYMBOLS=('1234567890','@#€%&*()-','é🙂?!/_.')
MORE=('`~^|\\[]{}$','+=<>:;\'",','É🙂?!/_.')


class Keyboard:
    def __init__(self,tap,width=360,height=720):
        self.tap=lambda x,y:tap(5+(x-5)*(width-10)/350,height-720+y)
        self.page=0

    def backspace(self):
        self.tap(333,609)

    def enter(self):
        self.tap(248,663)

    def letters(self):
        if self.page:
            self.tap(30,663)
            self.page=0

    def type_ascii(self,text):
        if not all(' '<=ch<='~' for ch in text):
            raise ValueError('The replay supports printable ASCII only')
        for ch in text:
            if ch==' ':
                self.tap(140,663)
                continue
            wanted=0 if ch.isalpha() else 1 if any(ch in row for row in SYMBOLS) else 2
            if not self.page and wanted:
                self.tap(30,663)
                self.page=1
            if self.page and not wanted:
                self.letters()
            if self.page!=wanted:
                self.tap(28,609)
                self.page=wanted
            if ch.isupper():
                self.tap(28,609)
            rows=(LETTERS,SYMBOLS,MORE)[self.page]
            row,column=next((r,line.index(ch.lower())) for r,line in enumerate(rows) if ch.lower() in line)
            if row<2:
                count=len(rows[row]);width=(350-4*(count-1))/count
                x=5+width/2+column*(width+4)
            else:
                x=69.21429+column*36.92857
            self.tap(x,(504,557,609)[row])


class Keys:
    """Key centres of the letters page inside Tarot's reported keyboard rectangle."""

    def __init__(self, rect):
        self.left, self.top, self.width = rect['x']+5, rect['y']+5, rect['width']-10
        self.row = (rect['height']-10-34-12)/4

    def letter(self, letter):
        row = next(index for index, letters in enumerate(LETTERS) if letter in letters)
        count, column = len(LETTERS[row]), LETTERS[row].index(letter)
        side = self.width*.125+4 if row == 2 else 0
        key = (self.width-2*side-4*(count-1))/count
        return self.left+side+key/2+column*(key+4), self.top+34+self.row/2+row*(self.row+4)

    def backspace(self):
        return self.left+self.width*.9375, self.letter('m')[1]

    def enter(self):
        return self.left+self.width*.695, self.letter('m')[1]+self.row+4

    def offer(self, index, count):
        return self.left+self.width*(index+.5)/count, self.top+15
