"""Writes the settings the desktop program starts with: library, designs, views, server."""
import json,os,uuid,hashlib
W=os.environ['W']
tok=json.load(open(W+'/run/token.json')); me=json.load(open(W+'/run/me.json')); ten=me['tenants'][0]['tenant']
rgb=lambda h:{'r':int(h[0:2],16),'g':int(h[2:4],16),'b':int(h[4:6],16)}
def font(col,size,weight=400,fam=None,shadow=False,italic=False,ital=None):
    return {"font_family":({"family":fam,"genereric_family":"Serif"} if fam else None),"font_size":{"Pt":size},"shadow":shadow,"line_height":1.3,
      "color":{**rgb(col),"a":255},"horizontal_alignment":"Centered","weight":weight,"italic":italic,"outline":None,
      "shadow_style":{"color":{"r":0,"g":0,"b":0,"a":190},"offset_x":0.0,"offset_y":2.0,"blur":14.0},"language":None}
def template(bg,fonts,image=None,transp=0,box=None,pad=(48,96),nw=100.0,limit=False):
    return {"fonts":fonts,"headline_index":0,"spoiler_index":1,"meta_index":2,"vertical_alignment":"Middle","spoiler_content_fontsize_factor":0.6,
     "background_color":rgb(bg),"background_transparency":transp,"padding":{"top":{"Px":float(pad[0])},"bottom":{"Px":float(pad[0])},"left":{"Px":float(pad[1])},"right":{"Px":float(pad[1])}},
     "background_image":image,"main_content_spoiler_content_padding":{"Px":32.0},
     "notation":{"width_percent":nw,"horizontal_alignment":"Centered","staff_line_height":1.0,"font_size":{"Pt":26.0},"scale":1.0,"limit_width":limit},
     "title_bold":True,"content_box":box,"balance_lines":True}
def design(name,desc,t,kind="Template"): return {"name":name,"description":desc,"presentation_design_settings":{kind:t}}
dawn=W+'/designs/Dawn.jpg'
img={"name":"Dawn","path":dawn,"file_type":"Image","md5_hash":hashlib.md5(open(dawn,'rb').read()).hexdigest(),"relative_path":None}
G="Georgia"
designs=[
 design("Default","",template("000000",[font("FFFFFF",32),font("FFFFFF",22),font("FFFFFF",16)],pad=(20,20))),
 design("Dawn","Mountains at first light, with soft white serif type.",template("0A0E22",[font("FFFFFF",42,400,G,True),font("F6D9B4",27,400,G,True),font("FFE2B0",19,400,G,True)],image=img,transp=10)),
 design("Midnight blue","Light text on deep blue with a touch of gold. Suits every service.",template("14213D",[font("F8F9FA",40),font("A9B8D4",26),font("E0B354",18)])),
 design("Candlelight","Cream serif type on warm brown, for quiet evenings and Christmas.",template("241C17",[font("F7EBD8",40,400,G),font("C2A886",26,400,G),font("D99A4E",18,400,G)])),
 design("Forest green","Serif type on dark green, calm and festive. Suits hymns.",template("12372A",[font("FBFAEE",40,400,G),font("ADC8B0",26,400,G),font("D8C27A",18,400,G)])),
 design("Daylight","Dark text on a light background, readable in bright rooms.",template("FAF8F3",[font("1F2D3A",40),font("5A6875",26),font("8A4B1F",18)])),
 design("Stage monitor","Current and next slide, clock and timer for speaker and band.",{"base":template("0B0F17",[font("FFFFFF",44),font("9FB2CC",30),font("E0B354",18)],pad=(20,24)),
   "layout":{"Speaker":{"next_slide_share":0.34,"next_position":"Below"}},
   "widgets":[{"kind":{"Clock":{"with_date":False}},"placement":"TopRight"},{"kind":{"ChapterTimer":{"warn_after_seconds":None}},"placement":"TopLeft"}]},"Monitor"),
 design("Phone","The same picture, set for a small upright screen.",template("0A0E22",[font("FFFFFF",21,400,G,True),font("F6D9B4",15,400,G,True),font("FFE2B0",13,400,G,True)],image=img,transp=10,pad=(20,14))),
]
U=lambda n:str(uuid.uuid5(uuid.NAMESPACE_DNS,n))
view=lambda n,d,o,e:{"id":U(n),"name":n,"design_index":d,"slide_settings_index":None,"output":o,"enabled":e,"focus":"Follow"}
s={"repositories":[{"name":"Hymns","removable":True,"writing_permissions":True,"repository_type":{"LocaleFilePath":W+'/library'}}],
 "wizard_completed":True,"presentation_designs":designs,
 "song_slide_settings":[{"name":"Hymns","description":"","title_slide":True,"show_spoiler":True,"show_meta_information":{"title_slide":True,"first_slide":False,"last_slide":False,"all_slides":False},
   "meta_syntax":"{{author}}","empty_last_slide":False,"max_lines":4,"language":{"SingleLanguage":None},"show_chords":True},
  {"name":"Text only","description":"","title_slide":True,"show_spoiler":False,"show_meta_information":{"title_slide":True,"first_slide":False,"last_slide":False,"all_slides":False},"meta_syntax":"{{author}}","empty_last_slide":False,"max_lines":4,"language":{"SingleLanguage":None},"show_chords":False}],
 "always_start_fullscreen":True,"show_presenter_console":True,"presenter_console_in_main_window":True,"presenter_console_grid_size":300,
 "stream":{"port":8420,"password":"","remote_password":"","design_index":None,"slide_settings_index":None},
 "views":[view("Projector",None,{"Screen":{"monitor_name":None}},True),{**view("Phones",7,{"Network":{"path":"/"}},True),"slide_settings_index":1},view("Stage",6,{"Network":{"path":"/stage"}},True)],
 "reference_view_index":0,
 "server_instances":[{"uuid":U("inst"),"url":"http://cantara.example.org","name":"Cantara Server","tenant":ten['uuid'],"tenant_name":ten['name'],"user_email":"media@example.org","user_name":"Media Team","sharing":True,"token_fallback":tok['access_token']}]}
c=W+'/home/.config/cantara'; os.makedirs(c,exist_ok=True)
json.dump(s,open(c+'/settings.json','w'),indent=1); json.dump({"width":1440.0,"height":860.0,"maximized":False},open(c+'/window.json','w'))
