module std.text;

public type TextBuilder = {
    private text: string,
};

impl TextBuilder {
    public flow new() -> TextBuilder ![] {
        return TextBuilder { text= "" };
    }
    public flow append(var self, part: string) -> unit ![] {
        self.text = self.text + part;
    }
    public flow append_char(var self, value: char) -> unit ![] {
        self.text = self.text + string { scalars= [value] };
    }
    public flow len_bytes(self) -> usize ![] {
        return self.text.length;
    }
    public flow is_empty(self) -> bool ![] {
        return self.text.length == 0;
    }
    public flow clear(var self) -> unit ![] {
        self.text = "";
    }
    public flow build(self) -> string ![] {
        return self.text;
    }
}
