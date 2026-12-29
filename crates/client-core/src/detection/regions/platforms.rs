// SPDX-License-Identifier: AGPL-3.0-only
// Native ports of RegionRestrictionCheck decisions; maintained directly in Rust.
// Upstream revision and modification notes: resources/ip-check/SOURCE.md.
// No shell interpreter or external utility is used at runtime.
use super::*;

pub(super) async fn execute(id: &str, ctx: &mut Context) -> Result<String> {
    match id {
        r#"MediaUnlockTest_ChatGPT"# => mediaunlocktest_chatgpt(ctx).await,
        r#"AIUnlockTest_Claude"# => aiunlocktest_claude(ctx).await,
        r#"AIUnlockTest_Gemini_location"# => aiunlocktest_gemini_location(ctx).await,
        r#"AIUnlockTest_Copilot"# => aiunlocktest_copilot(ctx).await,
        r#"MediaUnlockTest_PrimeVideo_Region"# => mediaunlocktest_primevideo_region(ctx).await,
        r#"MediaUnlockTest_BilibiliAnimeNew"# => mediaunlocktest_bilibilianimenew(ctx).await,
        r#"MediaUnlockTest_Dazn"# => mediaunlocktest_dazn(ctx).await,
        r#"MediaUnlockTest_Google"# => mediaunlocktest_google(ctx).await,
        r#"MediaUnlockTest_HotStar"# => mediaunlocktest_hotstar(ctx).await,
        r#"MediaUnlockTest_iQYI_Region"# => mediaunlocktest_iqyi_region(ctx).await,
        r#"MediaUnlockTest_Netflix"# => mediaunlocktest_netflix(ctx).await,
        r#"MediaUnlockTest_Spotify"# => mediaunlocktest_spotify(ctx).await,
        r#"GameTest_Steam"# => gametest_steam(ctx).await,
        r#"MediaUnlockTest_Tiktok"# => mediaunlocktest_tiktok(ctx).await,
        r#"MediaUnlockTest_TVBAnywhere"# => mediaunlocktest_tvbanywhere(ctx).await,
        r#"MediaUnlockTest_Viu.com"# => mediaunlocktest_viu_com(ctx).await,
        r#"MediaUnlockTest_Wikipedia_Editable"# => mediaunlocktest_wikipedia_editable(ctx).await,
        r#"MediaUnlockTest_YouTube_Premium"# => mediaunlocktest_youtube_premium(ctx).await,
        r#"MediaUnlockTest_YouTube_CDN"# => mediaunlocktest_youtube_cdn(ctx).await,
        r#"MediaUnlockTest_BahamutAnime"# => mediaunlocktest_bahamutanime(ctx).await,
        r#"MediaUnlockTest_BilibiliTW"# => mediaunlocktest_bilibilitw(ctx).await,
        r#"MediaUnlockTest_FridayVideo"# => mediaunlocktest_fridayvideo(ctx).await,
        r#"MediaUnlockTest_HamiVideo"# => mediaunlocktest_hamivideo(ctx).await,
        r#"MediaUnlockTest_KKTV"# => mediaunlocktest_kktv(ctx).await,
        r#"MediaUnlockTest_LineTV.TW"# => mediaunlocktest_linetv_tw(ctx).await,
        r#"MediaUnlockTest_LiTV"# => mediaunlocktest_litv(ctx).await,
        r#"MediaUnlockTest_MyVideo"# => mediaunlocktest_myvideo(ctx).await,
        r#"MediaUnlockTest_BilibiliHKMCTW"# => mediaunlocktest_bilibilihkmctw(ctx).await,
        r#"MediaUnlockTest_HoyTV"# => mediaunlocktest_hoytv(ctx).await,
        r#"MediaUnlockTest_MyTVSuper"# => mediaunlocktest_mytvsuper(ctx).await,
        r#"MediaUnlockTest_NBATV"# => mediaunlocktest_nbatv(ctx).await,
        r#"MediaUnlockTest_AbemaTV_IPTest"# => mediaunlocktest_abematv_iptest(ctx).await,
        r#"MediaUnlockTest_AnimeFesta"# => mediaunlocktest_animefesta(ctx).await,
        r#"MediaUnlockTest_DAnimeStore"# => mediaunlocktest_danimestore(ctx).await,
        r#"MediaUnlockTest_DMMTV"# => mediaunlocktest_dmmtv(ctx).await,
        r#"MediaUnlockTest_EroGameSpace"# => mediaunlocktest_erogamespace(ctx).await,
        r#"MediaUnlockTest_FOD"# => mediaunlocktest_fod(ctx).await,
        r#"MediaUnlockTest_HuluJP"# => mediaunlocktest_hulujp(ctx).await,
        r#"MediaUnlockTest_J:COM_ON_DEMAND"# => mediaunlocktest_j_com_on_demand(ctx).await,
        r#"MediaUnlockTest_Kancolle"# => mediaunlocktest_kancolle(ctx).await,
        r#"MediaUnlockTest_DAM"# => mediaunlocktest_dam(ctx).await,
        r#"MediaUnlockTest_Lemino"# => mediaunlocktest_lemino(ctx).await,
        r#"MediaUnlockTest_MGStage"# => mediaunlocktest_mgstage(ctx).await,
        r#"MediaUnlockTest_mora"# => mediaunlocktest_mora(ctx).await,
        r#"MediaUnlockTest_music.jp"# => mediaunlocktest_music_jp(ctx).await,
        r#"MediaUnlockTest_NHKPlus"# => mediaunlocktest_nhkplus(ctx).await,
        r#"MediaUnlockTest_Niconico"# => mediaunlocktest_niconico(ctx).await,
        r#"MediaUnlockTest_ProjectSekai"# => mediaunlocktest_projectsekai(ctx).await,
        r#"MediaUnlockTest_Radiko"# => mediaunlocktest_radiko(ctx).await,
        r#"MediaUnlockTest_RakutenMagazine"# => mediaunlocktest_rakutenmagazine(ctx).await,
        r#"MediaUnlockTest_RakutenTVJP"# => mediaunlocktest_rakutentvjp(ctx).await,
        r#"MediaUnlockTest_Telasa"# => mediaunlocktest_telasa(ctx).await,
        r#"MediaUnlockTest_unext"# => mediaunlocktest_unext(ctx).await,
        r#"MediaUnlockTest_VideoMarket"# => mediaunlocktest_videomarket(ctx).await,
        r#"MediaUnlockTest_wowow"# => mediaunlocktest_wowow(ctx).await,
        r#"MediaUnlockTest_AETV"# => mediaunlocktest_aetv(ctx).await,
        r#"MediaUnlockTest_AcornTV"# => mediaunlocktest_acorntv(ctx).await,
        r#"MediaUnlockTest_BritBox"# => mediaunlocktest_britbox(ctx).await,
        r#"MediaUnlockTest_CBCGem"# => mediaunlocktest_cbcgem(ctx).await,
        r#"MediaUnlockTest_Crave"# => mediaunlocktest_crave(ctx).await,
        r#"MediaUnlockTest_Crunchyroll"# => mediaunlocktest_crunchyroll(ctx).await,
        r#"MediaUnlockTest_CWTV"# => mediaunlocktest_cwtv(ctx).await,
        r#"MediaUnlockTest_DiscoveryPlus"# => mediaunlocktest_discoveryplus(ctx).await,
        r#"MediaUnlockTest_FuboTV"# => mediaunlocktest_fubotv(ctx).await,
        r#"MediaUnlockTest_FXNOW"# => mediaunlocktest_fxnow(ctx).await,
        r#"MediaUnlockTest_KBSAmerican"# => mediaunlocktest_kbsamerican(ctx).await,
        r#"MediaUnlockTest_KOCOWA"# => mediaunlocktest_kocowa(ctx).await,
        r#"MediaUnlockTest_MathsSpot"# => mediaunlocktest_mathsspot(ctx).await,
        r#"MediaUnlockTest_NBCTV"# => mediaunlocktest_nbctv(ctx).await,
        r#"MediaUnlockTest_NFLPlus"# => mediaunlocktest_nflplus(ctx).await,
        r#"MediaUnlockTest_ParamountPlus"# => mediaunlocktest_paramountplus(ctx).await,
        r#"MediaUnlockTest_PeacockTV"# => mediaunlocktest_peacocktv(ctx).await,
        r#"MediaUnlockTest_Philo"# => mediaunlocktest_philo(ctx).await,
        r#"MediaUnlockTest_PlutoTV"# => mediaunlocktest_plutotv(ctx).await,
        r#"MediaUnlockTest_SlingTV"# => mediaunlocktest_slingtv(ctx).await,
        r#"MediaUnlockTest_Shudder"# => mediaunlocktest_shudder(ctx).await,
        r#"MediaUnlockTest_Starz"# => mediaunlocktest_starz(ctx).await,
        r#"MediaUnlockTest_TLCGO"# => mediaunlocktest_tlcgo(ctx).await,
        r#"MediaUnlockTest_TubiTV"# => mediaunlocktest_tubitv(ctx).await,
        r#"MediaUnlockTest_DirecTVGO"# => mediaunlocktest_directvgo(ctx).await,
        r#"MediaUnlockTest_Amediateka"# => mediaunlocktest_amediateka(ctx).await,
        r#"MediaUnlockTest_BBCiPLAYER"# => mediaunlocktest_bbciplayer(ctx).await,
        r#"MediaUnlockTest_CanalPlus"# => mediaunlocktest_canalplus(ctx).await,
        r#"MediaUnlockTest_Channel4"# => mediaunlocktest_channel4(ctx).await,
        r#"MediaUnlockTest_DiscoveryPlusUK"# => mediaunlocktest_discoveryplusuk(ctx).await,
        r#"MediaUnlockTest_Eurosport"# => mediaunlocktest_eurosport(ctx).await,
        r#"MediaUnlockTest_FranceTV"# => mediaunlocktest_francetv(ctx).await,
        r#"MediaUnlockTest_ITVHUB"# => mediaunlocktest_itvhub(ctx).await,
        r#"MediaUnlockTest_MegogoTV"# => mediaunlocktest_megogotv(ctx).await,
        r#"MediaUnlockTest_MoviStarPlus"# => mediaunlocktest_movistarplus(ctx).await,
        r#"MediaUnlockTest_NPO_Start_Plus"# => mediaunlocktest_npo_start_plus(ctx).await,
        r#"MediaUnlockTest_RaiPlay"# => mediaunlocktest_raiplay(ctx).await,
        r#"MediaUnlockTest_RakutenTV"# => mediaunlocktest_rakutentv(ctx).await,
        r#"MediaUnlockTest_Sky_CH"# => mediaunlocktest_sky_ch(ctx).await,
        r#"MediaUnlockTest_SkyGo"# => mediaunlocktest_skygo(ctx).await,
        r#"MediaUnlockTest_SkyShowTime"# => mediaunlocktest_skyshowtime(ctx).await,
        r#"MediaUnlockTest_Viaplay"# => mediaunlocktest_viaplay(ctx).await,
        r#"MediaUnlockTest_ZDF"# => mediaunlocktest_zdf(ctx).await,
        r#"MediaUnlockTest_ABCiView"# => mediaunlocktest_abciview(ctx).await,
        r#"MediaUnlockTest_Channel10"# => mediaunlocktest_channel10(ctx).await,
        r#"MediaUnlockTest_Channel9"# => mediaunlocktest_channel9(ctx).await,
        r#"MediaUnlockTest_Docplay"# => mediaunlocktest_docplay(ctx).await,
        r#"MediaUnlockTest_SBSonDemand"# => mediaunlocktest_sbsondemand(ctx).await,
        r#"MediaUnlockTest_SkyGONZ"# => mediaunlocktest_skygonz(ctx).await,
        r#"MediaUnlockTest_ThreeNow"# => mediaunlocktest_threenow(ctx).await,
        r#"MediaUnlockTest_Afreeca"# => mediaunlocktest_afreeca(ctx).await,
        r#"MediaUnlockTest_CoupangPlay"# => mediaunlocktest_coupangplay(ctx).await,
        r#"MediaUnlockTest_KBSDomestic"# => mediaunlocktest_kbsdomestic(ctx).await,
        r#"MediaUnlockTest_PandaTV"# => mediaunlocktest_pandatv(ctx).await,
        r#"MediaUnlockTest_beIN_Sports"# => mediaunlocktest_bein_sports(ctx).await,
        r#"MediaUnlockTest_GalaxyPlay"# => mediaunlocktest_galaxyplay(ctx).await,
        r#"MediaUnlockTest_meWATCH"# => mediaunlocktest_mewatch(ctx).await,
        r#"MediaUnlockTest_MXPlayer"# => mediaunlocktest_mxplayer(ctx).await,
        r#"MediaUnlockTest_SonyLiv"# => mediaunlocktest_sonyliv(ctx).await,
        r#"MediaUnlockTest_StarhubTVPlus"# => mediaunlocktest_starhubtvplus(ctx).await,
        r#"MediaUnlockTest_Zee5"# => mediaunlocktest_zee5(ctx).await,
        r#"MediaUnlockTest_DStv"# => mediaunlocktest_dstv(ctx).await,
        r#"MediaUnlockTest_BeinConnect"# => mediaunlocktest_beinconnect(ctx).await,
        _ => bail!("检测项目不存在"),
    }
}

async fn mediaunlocktest_chatgpt(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://chatgpt.com"#.to_owned(),
            method: r#"HEAD"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: true,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    v.set(
        r#"tmpresult1"#,
        ctx.request(Request {
            url: r#"https://ios.chat.openai.com"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    v.set(
        r#"cf_details"#,
        json_field(
            &[v.get(r#"tmpresult1"#)].join(" "),
            &r#".cf_details"#.to_owned(),
        )?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result1"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"-i"#.to_owned(), r#"^location:"#.to_owned()],
        )?,
    );
    if (!(!(v.get(r#"result1"#)).is_empty())) {
        if (matches_pattern(
            &v.get(r#"tmpresult1"#),
            &r#"*blocked_why_headline*"#.to_owned(),
        )) {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No (Blocked)"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
        if (matches_pattern(
            &v.get(r#"tmpresult1"#),
            &r#"*unsupported_country_region_territory*"#.to_owned(),
        )) {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No (Unsupported Region)"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
        if (matches_pattern(&v.get(r#"cf_details"#), &r#"*(1)*"#.to_owned())) {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No (Disallowed ISP[1])"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
        if (matches_pattern(&v.get(r#"cf_details"#), &r#"*(2)*"#.to_owned())) {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No (Disallowed ISP[2])"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
        v.set(
            r#"main_status"#,
            select_fields(
                &[v.get(r#"tmpresult"#)].join(" "),
                &[r#"/^HTTP\// { code=$2 } END { print code }"#.to_owned()],
            )?,
        );
        v.set(
            r#"trace"#,
            ctx.request(Request {
                url: r#"https://chatgpt.com/cdn-cgi/trace"#.to_owned(),
                method: r#"GET"#.to_owned(),
                headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
                body: None,
                follow: true,
                headers_only: false,
                include_headers: false,
                fail_status: false,
                discard_body: false,
                timeout: 10,
                writeout: String::new(),
                cookie_store: false,
                cookie_load: false,
                retries: 0,
                tls13: false,
            })
            .await?,
        );
        v.set(r#"region"#, String::new());
        if !(select_lines(
            &[v.get(r#"trace"#)].join(" "),
            &[r#"-q"#.to_owned(), r#"^h=chatgpt.com"#.to_owned()],
        )?)
        .is_empty()
        {
            v.set(
                r#"region"#,
                map_characters(
                    &split_fields(
                        &select_lines(
                            &[v.get(r#"trace"#)].join(" "),
                            &[r#"-E"#.to_owned(), r#"^loc=[A-Z]{2}"#.to_owned()],
                        )?,
                        &[r#"-d="#.to_owned(), r#"-f2"#.to_owned()],
                    )?,
                    &[r#"-d"#.to_owned(), r#"\r"#.to_owned()],
                )?,
            );
        }
        if (v.get(r#"main_status"#) == r#"200"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Web Reachable (Region: "#.to_owned(),
                    v.get(r#"region"#),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        } else {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Yellow"#),
                    r#"No (Region: "#.to_owned(),
                    v.get(r#"region"#),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        }
    } else {
        v.set(
            r#"region1"#,
            select_fields(
                &select_lines(
                    &ctx.request(Request {
                        url: r#"https://chatgpt.com/cdn-cgi/trace"#.to_owned(),
                        method: r#"GET"#.to_owned(),
                        headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
                        body: None,
                        follow: true,
                        headers_only: false,
                        include_headers: false,
                        fail_status: false,
                        discard_body: false,
                        timeout: 10,
                        writeout: String::new(),
                        cookie_store: false,
                        cookie_load: false,
                        retries: 0,
                        tls13: false,
                    })
                    .await?,
                    &[r#"loc="#.to_owned()],
                )?,
                &[r#"-F="#.to_owned(), r#"{print $2}"#.to_owned()],
            )?,
        );
        if (matches_pattern(&v.get(r#"cf_details"#), &r#"*(1)*"#.to_owned())) {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Yellow"#),
                    r#"Web Only (Disallowed ISP[1])"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
        if (matches_pattern(&v.get(r#"cf_details"#), &r#"*(2)*"#.to_owned())) {
            output = decode_escapes(
                &[[
                    r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Yellow"#),
                    r#"Web Only (Disallowed ISP[2])"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
        output = decode_escapes(
            &[[
                r#"\r ChatGPT:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: "#.to_owned(),
                v.get(r#"region1"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn aiunlocktest_claude(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        select_lines(
            &ctx.request(Request {
                url: r#"https://claude.ai/"#.to_owned(),
                method: r#"GET"#.to_owned(),
                headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
                body: None,
                follow: true,
                headers_only: false,
                include_headers: false,
                fail_status: false,
                discard_body: true,
                timeout: 10,
                writeout: r#"%{url_effective}%{http_code}\n"#.to_owned(),
                cookie_store: false,
                cookie_load: false,
                retries: 0,
                tls13: false,
            })
            .await?,
            &[r#"-E"#.to_owned(), r#"unavailable|000"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Claude:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Claude:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Claude:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn aiunlocktest_gemini_location(ctx: &mut Context) -> Result<String> {
    Ok(format!(
        "Google Gemini Location: {}",
        google_location(ctx).await?
    ))
}

async fn aiunlocktest_copilot(ctx: &mut Context) -> Result<String> {
    // The former conversation endpoint is gone, so this only confirms that the site answers.
    // The exit region comes from the same-origin trace that every catalog item receives.
    let mut request = Request::get("https://copilot.microsoft.com/");
    request
        .headers
        .push(["user-agent".into(), Variables::new().get("UA_Browser")]);
    request.writeout = "\n%{http_code} %{redirect_url}".into();
    let response = ctx.request(request).await?;
    let (body, status) = response.rsplit_once('\n').unwrap_or_default();
    let result = match status.split_once(' ') {
        Some(("200", _)) => "Web Reachable",
        Some(("301" | "302" | "307" | "308", target))
            if target.starts_with("https://copilot.com/")
                || target.starts_with("https://copilot.microsoft.com/") =>
        {
            "Web Reachable"
        }
        Some(("403", _)) if body.contains("error code: 1009") => "No",
        _ => "Unknown",
    };
    Ok(format!("Microsoft Copilot: {result}"))
}

async fn mediaunlocktest_primevideo_region(ctx: &mut Context) -> Result<String> {
    // The home page exceeds the response limit; the public offer page carries the same region.
    let mut request = Request::browser("https://www.primevideo.com/offers/nonprimehomepage");
    request.follow = true;
    let (_, page) = reply(ctx, request).await?;
    let country = page
        .split_once("\"currentTerritory\":\"")
        .and_then(|(_, rest)| rest.split('"').next())
        .unwrap_or_default();
    if country.is_empty() {
        return Ok("Amazon Prime Video: Unknown".into());
    }
    if page.contains("\"isServiceRestricted\":true") {
        return Ok(format!(
            "Amazon Prime Video: {}",
            with_region("No", country)
        ));
    }
    let mut request = Request::get(&format!(
        r#"https://ab9f7h23rcdn.eu.api.amazonvideo.com/cdp/appleedge/getDataByTransform/v1/apple/detail/vod/v1.kt?itemId=amzn1.dv.gti.e6b39984-2bb6-f7d0-33e4-08ec574947f0&deviceId={}&deviceTypeId=A3JTVZS31ZJ340&density=2x&firmware=10.6800.16104.3&format=json&enabledFeatures=denarius.location.gen4.daric.siglos.siglosPartnerBilling.contentDescriptors.contentDescriptorsV2.productPlacement.zeno.seriesSearch.tapsV2.dateTimeLocalization.multiSourcedEvents.mseEventLevelOffers.liveWatchModal.lbv.daapi.maturityRatingDecoration.seasonTrailer.cleanSlate.xbdModalV2.xbdModalVdp.playbackPinV2.exploreTab.reactions.progBadging.atfEpTimeVis.prereleaseCx.vppaConsent.episodicRelease.movieVam.movieVamCatalog&journeyIngressContext=8%7CEgRzdm9k&osLocale=zh_Hans_CN&timeZoneId=Asia%2FShanghai&uxLocale=zh_CN"#,
        random_id()
    ));
    request.timeout = 10;
    request.follow = true;
    request.headers.push([
        "user-agent".into(),
        "PrimeVideo/10.68 (iPad; iOS 18.3.2; Scale/2.00)".into(),
    ]);
    let (status, title) = reply(ctx, request).await?;
    let result = if title.contains("您的设备使用了 VPN 或代理服务连接互联网请禁用并重试")
    {
        format!("No (VPN Detected; Region: {country})")
    } else if status == 0 {
        "Unknown".into()
    } else {
        with_region("Yes", country)
    };
    Ok(format!("Amazon Prime Video: {result}"))
}

async fn mediaunlocktest_bilibilianimenew(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    if (v.get(r#"1"#) == r#"6"#.to_owned()) {
        v.set(
            r#"bili_ip6"#,
            select_fields(
                &take_lines(
                    &ctx.resolve_host(&r#"api.bilibili.com"#.to_owned(), &r#"ahostsv6"#.to_owned())
                        .await?,
                    &[r#"-1"#.to_owned()],
                )?,
                &[r#"{print $1}"#.to_owned()],
            )?,
        );
        if ((v.get(r#"bili_ip6"#)).is_empty()) {
            v.set(r#"bili_ip6"#, r#"2409:8c54:1841:2002::22"#.to_owned());
            return Ok(output);
        }
        v.set(
            r#"tmp"#,
            ctx.request(Request {
                url: r#"https://api.bilibili.com/x/web-interface/zone"#.to_owned(),
                method: r#"GET"#.to_owned(),
                headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
                body: None,
                follow: true,
                headers_only: false,
                include_headers: false,
                fail_status: true,
                discard_body: false,
                timeout: 10,
                writeout: String::new(),
                cookie_store: false,
                cookie_load: false,
                retries: 0,
                tls13: false,
            })
            .await?,
        );
    } else {
        v.set(
            r#"tmp"#,
            ctx.request(Request {
                url: r#"https://api.bilibili.com/x/web-interface/zone"#.to_owned(),
                method: r#"GET"#.to_owned(),
                headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
                body: None,
                follow: true,
                headers_only: false,
                include_headers: false,
                fail_status: true,
                discard_body: false,
                timeout: 10,
                writeout: String::new(),
                cookie_store: false,
                cookie_load: false,
                retries: 0,
                tls13: false,
            })
            .await?,
        );
    }
    if (matches_pattern(&v.get(r#"tmp"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Bilibili Anime:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"country_code"#,
        json_field(
            &[v.get(r#"tmp"#)].join(" "),
            &r#".data.country_code"#.to_owned(),
        )?,
    );
    if (v.get(r#"country_code"#) == r#"86"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Bilibili Anime:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: CN)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"country_code"#) == r#"886"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Bilibili Anime:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: TW)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"country_code"#) == r#"852"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Bilibili Anime:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: HK)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"country_code"#) == r#"853"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Bilibili Anime:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: MO)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        v.set(
            r#"country"#,
            map_characters(
                &json_field(&[v.get(r#"tmp"#)].join(" "), &r#".data.country"#.to_owned())?,
                &[r#"-d"#.to_owned(), r#"""#.to_owned()],
            )?,
        );
        output = decode_escapes(
            &[[
                r#"\r Bilibili Anime:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No  (Country: "#.to_owned(),
                v.get(r#"country"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_dazn(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://startup.core.indazn.com/misl/v5/Startup"#.to_owned(), method: r#"POST"#.to_owned(), headers: vec![header_pair(&r#"Content-Type: application/json"#.to_owned())?], body: Some([r#"{"LandingPageKey":"generic","Languages":"zh-CN,zh,en","Platform":"web","PlatformAttributes":{},"Manufacturer":"","PromoCode":"","Version":"2"}"#.to_owned()].join("&")), follow: false, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Dazn:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (matches_pattern(
        &v.get(r#"tmpresult"#),
        &r#"*Security policy has been breached*"#.to_owned(),
    )) {
        output = decode_escapes(
            &[[
                r#"\r Dazn:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No  (Banned)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"*Forbidden*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Dazn:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No  (Banned)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"isAllowed"#,
        json_field(
            &[v.get(r#"tmpresult"#)].join(" "),
            &r#".Region.isAllowed"#.to_owned(),
        )?,
    );
    v.set(
        r#"region"#,
        map_characters(
            &json_field(
                &[v.get(r#"tmpresult"#)].join(" "),
                &r#".Region.GeolocatedCountry"#.to_owned(),
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    if (v.get(r#"isAllowed"#) == r#"true"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Dazn:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: "#.to_owned(),
                v.get(r#"region"#).to_uppercase(),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"isAllowed"#) == r#"false"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Dazn:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Dazn:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Unsupport"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_google(ctx: &mut Context) -> Result<String> {
    Ok(format!("Google Location: {}", google_location(ctx).await?))
}

async fn mediaunlocktest_hotstar(ctx: &mut Context) -> Result<String> {
    // Served regions redirect to their own path, for example /in or /sg. Exits that Hotstar
    // rejects stay on a static notice, and former regions are sent to Disney+.
    let mut request = Request::browser("https://www.hotstar.com");
    request.follow = true;
    request.headers_only = true;
    request.writeout = "\n%{http_code} %{url_effective}".into();
    let response = ctx.request(request).await?;
    let (headers, status) = response.rsplit_once('\n').unwrap_or_default();
    let (status, address) = status.split_once(' ').unwrap_or_default();
    let country = cookie_country(headers, "geo").unwrap_or_default();
    let site = address
        .strip_prefix("https://www.hotstar.com/")
        .and_then(|path| path.split(['/', '?']).next())
        .unwrap_or_default();
    let result = if status == "475" || address.contains("disneyplus.com") {
        with_region("No", &country)
    } else if status == "403" {
        refused(403).to_owned()
    } else if status == "200" && !country.is_empty() {
        // The United States path only announces that the service has closed there.
        let served = country.eq_ignore_ascii_case(site) && country != "US";
        with_region(if served { "Yes" } else { "No" }, &country)
    } else {
        "Unknown".to_owned()
    };
    Ok(format!("HotStar: {result}"))
}

async fn mediaunlocktest_iqyi_region(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://www.iq.com/");
    request.method = "HEAD".into();
    request.headers_only = true;
    let headers = ctx.request(request).await?;
    // `x-custom-client-ip: ADDRESS:us`; the address itself may be IPv6.
    let country = headers
        .lines()
        .find_map(|line| line.strip_prefix("x-custom-client-ip:"))
        .and_then(|value| value.rsplit(':').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let site = headers
        .lines()
        .filter_map(|line| line.strip_prefix("set-cookie:"))
        .find_map(|cookie| cookie.trim().strip_prefix("mod=")?.split(';').next());
    let result = match site {
        _ if country == "CN" => with_region("Mainland", &country),
        Some("intl") => with_region("No", &country),
        Some(site) if !site.is_empty() => with_region("Yes", &country),
        _ => "Unknown".into(),
    };
    Ok(format!("iQyi Oversea: {result}"))
}

async fn mediaunlocktest_netflix(ctx: &mut Context) -> Result<String> {
    // Two licensed titles. The page of a title that this exit cannot watch says "Oh no!".
    let region = Regex::new(r#""requestCountry":\{[^{}]*?"id":"([A-Z]{2})""#)?;
    let mut country = String::new();
    let (mut watchable, mut limited) = (false, 0);
    for title in ["81280792", "70143836"] {
        let mut request = Request::browser(&format!("https://www.netflix.com/title/{title}"));
        request.follow = true;
        request.tls13 = true;
        let (status, body) = reply(ctx, request).await?;
        if country.is_empty()
            && let Some(found) = region.captures(&body)
        {
            country = found[1].to_owned();
        }
        watchable |= status == 200 && body.contains("og:video");
        limited += usize::from(status == 200 && body.contains("Oh no!"));
    }
    let result = if watchable {
        "Yes"
    } else if limited == 2 {
        "Originals Only"
    } else {
        "Unknown"
    };
    Ok(format!("Netflix: {}", with_region(result, &country)))
}

async fn mediaunlocktest_spotify(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.spotify.com/tw/signup"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Spotify Region:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"country"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[
                r#"-Eo"#.to_owned(),
                r#"geoCountry.*","geoCountryMarket""#.to_owned(),
            ],
        )?,
    );
    if (!(v.get(r#"country"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Spotify Region:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                slice_text(&v.get(r#"country"#), 13, Some(-20)),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Spotify Region:\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn gametest_steam(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        split_fields(
            &select_lines(
                &ctx.request(Request {
                    url: r#"https://store.steampowered.com/app/761830"#.to_owned(),
                    method: r#"GET"#.to_owned(),
                    headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
                    body: None,
                    follow: true,
                    headers_only: false,
                    include_headers: false,
                    fail_status: true,
                    discard_body: false,
                    timeout: 10,
                    writeout: String::new(),
                    cookie_store: false,
                    cookie_load: false,
                    retries: 0,
                    tls13: false,
                })
                .await?,
                &[r#"priceCurrency"#.to_owned()],
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned(), r#"-f4"#.to_owned()],
        )?,
    );
    if (!(!(v.get(r#"result"#)).is_empty())) {
        output = decode_escapes(
            &[[
                r#"\r Steam Currency:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Steam Currency:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                v.get(r#"result"#),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_tiktok(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://www.tiktok.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{url_effective}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    v.set(
        r#"result1"#,
        ctx.request(Request {
            url: r#"https://www.tiktok.com/passport/web/store_region/"#.to_owned(),
            method: r#"POST"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Tiktok:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Tiktok:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"region"#,
        map_characters(
            &json_field(
                &[v.get(r#"result1"#)].join(" "),
                &r#".data.store_region"#.to_owned(),
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"*/about"#.to_owned()))
        || (matches_pattern(&v.get(r#"result"#), &r#"*/status*"#.to_owned()))
        || (matches_pattern(&v.get(r#"result"#), &r#"*landing*"#.to_owned()))
    {
        if (v.get(r#"region"#) == r#"cn"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r Tiktok:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Yellow"#),
                    r#"Provided by Douyin"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        } else {
            output = decode_escapes(
                &[[
                    r#"\r Tiktok:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No  (Region: "#.to_owned(),
                    v.get(r#"region"#).to_uppercase(),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
    } else {
        output = decode_escapes(
            &[[
                r#"\r Tiktok:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: "#.to_owned(),
                v.get(r#"region"#).to_uppercase(),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Tiktok:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_tvbanywhere(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://uapisfm.tvbanywhere.com.sg/geoip/check/platform/android"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if ((v.get(r#"tmpresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r TVBAnywhere+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_21Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"region"#,
        map_characters(
            &json_field(
                &[v.get(r#"tmpresult"#)].join(" "),
                &r#".country"#.to_owned(),
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    v.set(
        r#"result"#,
        json_field(
            &[v.get(r#"tmpresult"#)].join(" "),
            &r#".allow_in_this_country"#.to_owned(),
        )?,
    );
    if (v.get(r#"region"#) == r#"HK"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r TVBAnywhere+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Yellow"#),
                r#"Serviced by MyTvSuper (Region: "#.to_owned(),
                v.get(r#"region"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (v.get(r#"result"#) == r#"true"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r TVBAnywhere+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: "#.to_owned(),
                v.get(r#"region"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"false"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r TVBAnywhere+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No  (Region: "#.to_owned(),
                v.get(r#"region"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r TVBAnywhere+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_viu_com(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.viu.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{url_effective}\n"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    v.set(
        r#"banresult"#,
        ctx.request(Request {
            url: r#"https://d3o7oi00quuwqu.cloudfront.net"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"tmpresult"#) == r#"000"#.to_owned())
        || (v.get(r#"banresult"#) == r#"curl*"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Viu.com:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        split_fields(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"-f5"#.to_owned(), r#"-d/"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        if (v.get(r#"result"#) == r#"no-service"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r Viu.com:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        } else {
            v.set(
                r#"result"#,
                map_characters(
                    &[v.get(r#"result"#)].join(" "),
                    &[r#"[:lower:]"#.to_owned(), r#"[:upper:]"#.to_owned()],
                )?,
            );
            if (matches_pattern(&v.get(r#"banresult"#), &r#"*block access*"#.to_owned())) {
                output = decode_escapes(
                    &[[
                        r#"\r Viu.com:\t\t\t\t"#.to_owned(),
                        v.get(r#"Font_Red"#),
                        r#"No  (Region: "#.to_owned(),
                        v.get(r#"result"#),
                        r#")"#.to_owned(),
                        v.get(r#"Font_Suffix"#),
                        r#"\n"#.to_owned(),
                    ]
                    .concat()]
                    .join(" "),
                );
                return Ok(output);
            } else {
                output = decode_escapes(
                    &[[
                        r#"\r Viu.com:\t\t\t\t"#.to_owned(),
                        v.get(r#"Font_Green"#),
                        r#"Yes (Region: "#.to_owned(),
                        v.get(r#"result"#),
                        r#")"#.to_owned(),
                        v.get(r#"Font_Suffix"#),
                        r#"\n"#.to_owned(),
                    ]
                    .concat()]
                    .join(" "),
                );
                return Ok(output);
            }
        }
    } else {
        output = decode_escapes(
            &[[
                r#"\r Viu.com:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_wikipedia_editable(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://en.wikipedia.org/w/index.php?title=Wikipedia:WikiProject_on_open_proxies&action=edit"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: false, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if ((v.get(r#"tmpresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Wikipedia Editability:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"-i"#.to_owned(), r#"This IP address has been"#.to_owned()],
        )?,
    );
    if ((v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Wikipedia Editability:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Wikipedia Editability:\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"No"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_youtube_premium(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.youtube.com/premium"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![
                [r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)],
                header_pair(&r#"Accept-Language: en"#.to_owned())?,
            ],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r YouTube Premium:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"isCN"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"www.google.cn"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"isCN"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r YouTube Premium:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#" "#.to_owned(),
                v.get(r#"Font_Green"#),
                r#" (Region: CN)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#" \n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"region"#,
        split_fields(
            &replace_text(
                &select_lines(
                    &[v.get(r#"tmpresult"#)].join(" "),
                    &[r#"countryCode"#.to_owned()],
                )?,
                &[r#"s/.*"countryCode"//"#.to_owned()],
            )?,
            &[r#"-f2"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    v.set(
        r#"isAvailable"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"purchaseButtonOverride"#.to_owned()],
        )?,
    );
    v.set(
        r#"isAvailable2"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"Start trial"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"isAvailable"#)).is_empty())
        || (!(v.get(r#"isAvailable2"#)).is_empty())
        || (!(v.get(r#"region"#)).is_empty())
    {
        if (!(v.get(r#"region"#)).is_empty()) {
            output = decode_escapes(
                &[[
                    r#"\r YouTube Premium:\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes (Region: "#.to_owned(),
                    v.get(r#"region"#),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        } else {
            output = decode_escapes(
                &[[
                    r#"\r YouTube Premium:\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
    } else {
        if (!(v.get(r#"region"#)).is_empty()) {
            output = decode_escapes(
                &[[
                    r#"\r YouTube Premium:\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No  (Region: "#.to_owned(),
                    v.get(r#"region"#),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#" \n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        } else {
            output = decode_escapes(
                &[[
                    r#"\r YouTube Premium:\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"Failed (Unexpected Result)"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#" \n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
    }
    output = decode_escapes(
        &[[
            r#"\r YouTube Premium:\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_youtube_cdn(ctx: &mut Context) -> Result<String> {
    let (_, body) = reply(
        ctx,
        Request::browser("https://redirector.googlevideo.com/report_mapping?di=no"),
    )
    .await?;
    // `ADDRESS => sfo03s28 (PREFIX)`; a cache inside a carrier is named `carrier-nrt1`.
    let Some(node) = body
        .split_once("=>")
        .and_then(|(_, rest)| rest.split_whitespace().next())
    else {
        return Ok("YouTube CDN: Unknown".into());
    };
    let (carrier, site) = match node.split_once('-') {
        Some((carrier, site)) => (Some(carrier.to_ascii_uppercase()), site),
        None => (None, node),
    };
    let airport: String = site
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .take(3)
        .collect::<String>()
        .to_ascii_uppercase();
    let airports = Variables::new().get("IATACode");
    let city = airports.lines().find_map(|line| {
        let mut fields = line.split('|').map(str::trim);
        let city = fields.next()?;
        (airport.len() == 3 && fields.nth(1) == Some(airport.as_str())).then_some(city)
    });
    Ok(match (carrier, city) {
        (Some(carrier), Some(city)) => format!("YouTube CDN: {carrier} in {city} ({node})"),
        (None, Some(city)) => format!("YouTube CDN: {city} ({node})"),
        (_, None) => format!("YouTube CDN: {node}"),
    })
}

async fn mediaunlocktest_bahamutanime(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpdeviceid"#,
        ctx.request(Request {
            url: r#"https://ani.gamer.com.tw/ajax/getdeviceid.php"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: true,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpdeviceid"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Bahamut Anime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        ctx.clear_cookies();
        return Ok(output);
    }
    v.set(
        r#"tempdeviceid"#,
        map_characters(
            &select_fields(
                &select_lines(
                    &json_field(&[v.get(r#"tmpdeviceid"#)].join(" "), &".")?,
                    &[r#"deviceid"#.to_owned()],
                )?,
                &[r#"{print $2}"#.to_owned()],
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: [
                r#"https://ani.gamer.com.tw/ajax/token.php?adID=89422&sn=38832&device="#.to_owned(),
                v.get(r#"tempdeviceid"#),
            ]
            .concat(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: true,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    v.set(
        r#"tmpresult2"#,
        ctx.request(Request {
            url: [
                r#"https://ani.gamer.com.tw/ajax/token.php?adID=89422&sn=37783&device="#.to_owned(),
                v.get(r#"tempdeviceid"#),
            ]
            .concat(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: true,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        || (matches_pattern(&v.get(r#"tmpresult2"#), &r#"curl*"#.to_owned()))
    {
        output = decode_escapes(
            &[[
                r#"\r Bahamut Anime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    ctx.clear_cookies();
    v.set(
        r#"result"#,
        select_lines(
            &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
            &[r#"animeSn"#.to_owned()],
        )?,
    );
    v.set(
        r#"result2"#,
        select_lines(
            &json_field(&[v.get(r#"tmpresult2"#)].join(" "), &".")?,
            &[r#"animeSn"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) && (!(v.get(r#"result2"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Bahamut Anime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: TW)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (!(v.get(r#"result2"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Bahamut Anime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: HK/MO)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Bahamut Anime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_bilibilitw(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"randsession"#, random_id());
    v.set(r#"result"#, ctx.request(Request { url: [r#"https://api.bilibili.com/pgc/player/web/playurl?avid=50762638&cid=100279344&qn=0&type=&otype=json&ep_id=268176&fourk=1&fnver=0&fnval=16&session="#.to_owned(), v.get(r#"randsession"#), r#"&module=bangumi"#.to_owned()].concat(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (!matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        v.set(
            r#"result"#,
            split_fields(
                &select_fields(
                    &take_lines(
                        &select_lines(
                            &json_field(&[v.get(r#"result"#)].join(" "), &".")?,
                            &[r#""code""#.to_owned()],
                        )?,
                        &[r#"-1"#.to_owned()],
                    )?,
                    &[r#"{print $2}"#.to_owned()],
                )?,
                &[r#"-d"#.to_owned(), r#","#.to_owned(), r#"-f1"#.to_owned()],
            )?,
        );
        if (v.get(r#"result"#) == r#"0"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r Bilibili Taiwan Only:\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        } else if (v.get(r#"result"#) == r#"-10403"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r Bilibili Taiwan Only:\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        } else {
            output = decode_escapes(
                &[[
                    r#"\r Bilibili Taiwan Only:\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"Failed"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#" "#.to_owned(),
                    v.get(r#"Font_SkyBlue"#),
                    r#"("#.to_owned(),
                    v.get(r#"result"#),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        }
    } else {
        output = decode_escapes(
            &[[
                r#"\r Bilibili Taiwan Only:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_fridayvideo(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://video.friday.tw/api2/streaming/get?streamingId=122581&streamingType=2&contentType=4&contentId=1&clientId="#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Friday Video:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        map_characters(
            &json_field(&[v.get(r#"tmpresult"#)].join(" "), &r#".code"#.to_owned())?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) != r#"null"#.to_owned()) {
        if (v.get(r#"result"#) == r#"1006"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r Friday Video:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        } else if (v.get(r#"result"#) == r#"0000"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r Friday Video:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        } else {
            output = decode_escapes(
                &[[
                    r#"\r Friday Video:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"Unknown (Code: "#.to_owned(),
                    v.get(r#"result"#),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
    } else {
        output = decode_escapes(
            &[[
                r#"\r Friday Video:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_hamivideo(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://hamivideo.hinet.net/api/play.do?id=OTT_VOD_0000249064&freeProduct=1"#
                .to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Hami Video:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"checkfailed"#,
        split_fields(
            &select_lines(
                &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
                &[r#"code"#.to_owned()],
            )?,
            &[r#"-f4"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    if (v.get(r#"checkfailed"#) == r#"06001-106"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Hami Video:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"checkfailed"#) == r#"06001-107"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Hami Video:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Hami Video:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_kktv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://api.kktv.me/v3/ipcheck"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r KKTV:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        split_fields(
            &select_lines(
                &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
                &[r#"country"#.to_owned()],
            )?,
            &[r#"-f4"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) == r#"TW"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r KKTV:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r KKTV:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_linetv_tw(ctx: &mut Context) -> Result<String> {
    // A content network caches this answer for other visitors unless the origin differs.
    let mut request = Request::browser("https://www.linetv.tw/api/geo");
    request.headers.push([
        "origin".into(),
        format!("https://{}.linetv.tw", random_id()),
    ]);
    let (_, body) = reply(ctx, request).await?;
    let country = json_text(&body, "/country").unwrap_or_default();
    Ok(format!("LineTV.TW: {}", served_in(&["TW"], &country)))
}

async fn mediaunlocktest_litv(ctx: &mut Context) -> Result<String> {
    let mut request = Request::get("https://www.litv.tv/api/get-urls");
    request.method = "POST".into();
    request.timeout = 10;
    request
        .headers
        .push(header_pair("Content-Type: application/json")?);
    request.body = Some(
        serde_json::json!({
            "AssetId": "iNEWS",
            "MediaType": "channel",
            "puid": uuid::Uuid::new_v4().to_string(),
        })
        .to_string(),
    );
    let body = ctx.request(request).await?;
    let result = match json_field(&body, ".error.code").as_deref() {
        Ok("42000087") => "No",
        Ok("42000075") if !ctx.denied => "Yes",
        _ if !ctx.denied && body.contains("\"AssetURLs\"") => "Yes",
        _ => "Unknown",
    };
    Ok(format!("LiTV: {result}"))
}

async fn mediaunlocktest_myvideo(ctx: &mut Context) -> Result<String> {
    let result = final_address(
        ctx,
        "https://www.myvideo.net.tw/login.do",
        &["outside-service-area", "serviceAreaBlock"],
    )
    .await?;
    Ok(format!("MyVideo: {result}"))
}

async fn mediaunlocktest_bilibilihkmctw(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"randsession"#, random_id());
    v.set(r#"result"#, ctx.request(Request { url: [r#"https://api.bilibili.com/pgc/player/web/playurl?avid=18281381&cid=29892777&qn=0&type=&otype=json&ep_id=183799&fourk=1&fnver=0&fnval=16&session="#.to_owned(), v.get(r#"randsession"#), r#"&module=bangumi"#.to_owned()].concat(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (!matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        v.set(
            r#"result"#,
            split_fields(
                &select_fields(
                    &take_lines(
                        &select_lines(
                            &json_field(&[v.get(r#"result"#)].join(" "), &".")?,
                            &[r#""code""#.to_owned()],
                        )?,
                        &[r#"-1"#.to_owned()],
                    )?,
                    &[r#"{print $2}"#.to_owned()],
                )?,
                &[r#"-d"#.to_owned(), r#","#.to_owned(), r#"-f1"#.to_owned()],
            )?,
        );
        if (v.get(r#"result"#) == r#"0"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r BiliBili Hongkong/Macau/Taiwan:\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        } else if (v.get(r#"result"#) == r#"-10403"#.to_owned()) {
            output = decode_escapes(
                &[[
                    r#"\r BiliBili Hongkong/Macau/Taiwan:\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        } else {
            output = decode_escapes(
                &[[
                    r#"\r BiliBili Hongkong/Macau/Taiwan:\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"Failed"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#" "#.to_owned(),
                    v.get(r#"Font_SkyBlue"#),
                    r#"("#.to_owned(),
                    v.get(r#"result"#),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        }
    } else {
        output = decode_escapes(
            &[[
                r#"\r BiliBili Hongkong/Macau/Taiwan:\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_hoytv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://hoytv-live-stream.hoy.tv/ch78/index-fhd.m3u8"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r HOY TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r HOY TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r HOY TV:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_mytvsuper(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        map_characters(
            &select_fields(
                &select_lines(
                    &json_field(
                        &ctx.request(Request {
                            url: r#"https://www.mytvsuper.com/api/auth/getSession/self/"#
                                .to_owned(),
                            method: r#"GET"#.to_owned(),
                            headers: vec![],
                            body: None,
                            follow: false,
                            headers_only: false,
                            include_headers: false,
                            fail_status: false,
                            discard_body: false,
                            timeout: 10,
                            writeout: String::new(),
                            cookie_store: false,
                            cookie_load: false,
                            retries: 0,
                            tls13: false,
                        })
                        .await?,
                        &".",
                    )?,
                    &[r#"region"#.to_owned()],
                )?,
                &[r#"{print $2}"#.to_owned()],
            )?,
            &[r#"-d"#.to_owned(), r#","#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) == r#"1"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r MyTVSuper:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r MyTVSuper:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r MyTVSuper:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_nbatv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.nba.com/watch/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r NBA TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"Service is not available in your region"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r NBA TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r NBA TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_abematv_iptest(ctx: &mut Context) -> Result<String> {
    let mut request = Request::get("https://api.abema.io/v1/ip/check?device=android");
    request.timeout = 10;
    request.follow = true;
    request
        .headers
        .push(["user-agent".into(), Variables::new().get("UA_Dalvik")]);
    let (status, body) = reply(ctx, request).await?;
    let country = json_text(&body, "/isoCountryCode").unwrap_or_default();
    let result = if status == 200 && country == "JP" {
        "Yes (Region: JP)".into()
    } else if status == 200 && !country.is_empty() {
        with_region("Oversea Only", &country)
    } else if json_text(&body, "/message").as_deref() == Some("anonymous_ip") {
        "No (Disallowed ISP)".into()
    } else {
        "Unknown".into()
    };
    Ok(format!("Abema.TV: {result}"))
}

async fn mediaunlocktest_animefesta(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result1"#,
        ctx.request(Request {
            url: r#"https://api-animefesta.iowl.jp/v1/titles/1"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![
                [r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)],
                header_pair(&r#"x-requested-with: XMLHttpRequest"#.to_owned())?,
            ],
            body: None,
            follow: true,
            headers_only: true,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result1"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r AnimeFesta:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (v.get(r#"result1"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r AnimeFesta:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result1"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r AnimeFesta:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r AnimeFesta:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_danimestore(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://animestore.docomo.ne.jp/animestore/reg_pc"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if ((v.get(r#"tmpresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r D Anime Store:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"isBlocked"#,
        select_lines(&[v.get(r#"tmpresult"#)].join(" "), &[r#"海外"#.to_owned()])?,
    );
    if (!(v.get(r#"isBlocked"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r D Anime Store:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r D Anime Store:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_dmmtv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://api.beacon.dmm.com/v1/streaming/start"#.to_owned(), method: r#"POST"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: Some([r#"{"player_name":"dmmtv_browser","player_version":"0.0.0","content_type_detail":"VOD_SVOD","content_id":"11uvjcm4fw2wdu7drtd1epnvz","purchase_product_id":null}"#.to_owned()].join("&")), follow: false, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r DMM TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"checkfailed"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"FOREIGN"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"checkfailed"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r DMM TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"checksuccess"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"UNAUTHORIZED"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"checksuccess"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r DMM TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r DMM TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Unsupported"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_erogamespace(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        select_lines(
            &ctx.request(Request {
                url: r#"https://erogamescape.org"#.to_owned(),
                method: r#"GET"#.to_owned(),
                headers: vec![],
                body: None,
                follow: true,
                headers_only: false,
                include_headers: false,
                fail_status: false,
                discard_body: false,
                timeout: 3,
                writeout: String::new(),
                cookie_store: false,
                cookie_load: false,
                retries: 0,
                tls13: false,
            })
            .await?,
            &[r#"18歳"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r EroGameSpace:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if ((v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r EroGameSpace:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_fod(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://geocontrol1.stream.ne.jp/fod-geo/check.xml?time=1624504256"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r FOD(Fuji TV):\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set("?", if (select_lines(&[v.get(r#"tmpresult"#)].join(" "), &[r#"true"#.to_owned()])?).is_empty() { "1" } else { "0" }.to_owned());
    if (number(&v.get(r#"?"#)) == number(&r#"0"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r FOD(Fuji TV):\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r FOD(Fuji TV):\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_hulujp(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        select_lines(
            &ctx.request(Request {
                url: r#"https://id.hulu.jp"#.to_owned(),
                method: r#"GET"#.to_owned(),
                headers: vec![
                    [r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)],
                    header_pair(&r#"Priority: u=1"#.to_owned())?,
                    header_pair(&r#"Accept: */*;q=0.8"#.to_owned())?,
                    header_pair(&r#"Accept-Language: en-US,en;q=0.5"#.to_owned())?,
                    header_pair(&r#"Accept-Encoding: none"#.to_owned())?,
                    header_pair(&r#"Sec-Ch-Ua-Mobile: ?0"#.to_owned())?,
                    header_pair(&r#"Sec-Ch-Ua-Platform: ?0"#.to_owned())?,
                    header_pair(&r#"Sec-Fetch-Dest: document"#.to_owned())?,
                    header_pair(&r#"Sec-Fetch-Mode: navigate"#.to_owned())?,
                    header_pair(&r#"Sec-Fetch-Site: none"#.to_owned())?,
                    header_pair(&r#"Sec-Fetch-User: ?1"#.to_owned())?,
                    header_pair(&r#"Upgrade-Insecure-Requests: 1"#.to_owned())?,
                ],
                body: None,
                follow: true,
                headers_only: false,
                include_headers: false,
                fail_status: false,
                discard_body: true,
                timeout: 10,
                writeout: r#"%{url_effective}%{http_code}\n"#.to_owned(),
                cookie_store: false,
                cookie_load: false,
                retries: 0,
                tls13: false,
            })
            .await?,
            &[r#"-E"#.to_owned(), r#"restrict|403|000"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Hulu Japan:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Hulu Japan:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Hulu Japan:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_j_com_on_demand(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://id.zaq.ne.jp"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r J:com On Demand:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"404"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r J:com On Demand:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r J:com On Demand:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r J:com On Demand:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unexpected Result: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_kancolle(ctx: &mut Context) -> Result<String> {
    let result = web_page(
        ctx,
        "http://w00g.kancolle-server.com/kcscontents/news/",
        &[],
    )
    .await?;
    Ok(format!("Kancolle Japan: {result}"))
}

async fn mediaunlocktest_dam(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"http://cds1.clubdam.com/vhls-cds1/site/xbox/sample_1.mp4.m3u8"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Karaoke@DAM:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Karaoke@DAM:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Karaoke@DAM:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Karaoke@DAM:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unexpected Result: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_lemino(ctx: &mut Context) -> Result<String> {
    let mut request =
        Request::browser("https://if.lemino.docomo.ne.jp/v1/user/delivery/watch/ready");
    request.method = "POST".into();
    request.body = Some(String::new());
    let (_, body) = reply(ctx, request).await?;
    let result = match json_text(&body, "/result_code").as_deref() {
        Some("WEBW100100") => "No",
        Some("WEBW300100") => "Yes",
        _ if body.contains("CloudFront") => "No (Blocked)",
        _ => "Unknown",
    };
    Ok(format!("Lemino: {result}"))
}

async fn mediaunlocktest_mgstage(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://www.mgstage.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: false,
            headers_only: true,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r MGStage:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r MGStage:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r MGStage:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r MGStage:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed ("#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_mora(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"result"#, ctx.request(Request { url: format!(r#"https://mora.jp/buy?__requestToken={}&returnUrl=https%3A%2F%2Fmora.jp%2Fpackage%2F43000087%2FTFDS01006B00Z%2F%3Ffmid%3DTOPRNKS%26trackMaterialNo%3D31168909&fromMoraUx=false&deleteMaterial="#, timestamp(true)), method: r#"GET"#.to_owned(), headers: vec![header_pair(&r#"host: mora.jp"#.to_owned())?], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: true, timeout: 10, writeout: r#"%{http_code}"#.to_owned(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Mora:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Mora:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"500"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Mora:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Mora:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_music_jp(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://overseaauth.music-book.jp/globalIpcheck.js"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r music.jp:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r music.jp:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_nhkplus(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://location-plus.nhk.jp/geoip/area.json"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r NHK+:\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r NHK+:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result1"#,
        split_fields(
            &select_fields(
                &select_lines(
                    &json_field(&[v.get(r#"result"#)].join(" "), &".")?,
                    &[r#"country_code"#.to_owned()],
                )?,
                &[r#"{print $2}"#.to_owned()],
            )?,
            &[
                r#"-d"#.to_owned(),
                r#"""#.to_owned(),
                r#"-f"#.to_owned(),
                r#"2"#.to_owned(),
            ],
        )?,
    );
    if (v.get(r#"result1"#) == r#"JP"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r NHK+:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r NHK+:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r NHK+:\t\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_niconico(ctx: &mut Context) -> Result<String> {
    // The page answers 200 everywhere; its embedded data names the regional restriction.
    let (status, body) = reply(
        ctx,
        Request::browser("https://www.nicovideo.jp/watch/so23017073"),
    )
    .await?;
    let result = if body.contains("DOMESTIC_VIDEO") {
        "No"
    } else if status == 200
        && body.contains("so23017073")
        && !body.contains("errorCode&quot;:&quot;")
    {
        "Yes"
    } else {
        "Unknown"
    };
    Ok(format!("Niconico: {result}"))
}

async fn mediaunlocktest_projectsekai(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"result"#, ctx.request(Request { url: r#"https://game-version.sekai.colorfulpalette.org/1.8.1/3ed70b6a-8352-4532-b819-108837926ff5"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), r#"pjsekai/48 CFNetwork/1240.0.4 Darwin/20.6.0"#.to_owned()]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: true, timeout: 10, writeout: r#"%{http_code}"#.to_owned(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Project Sekai:\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Project Sekai:\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Project Sekai:\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Project Sekai:\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unexpected Result: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_radiko(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://radiko.jp/area?_=1625406539531"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Radiko:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"checkfailed"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"class="OUT""#.to_owned()],
        )?,
    );
    if (!(v.get(r#"checkfailed"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Radiko:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"checksuccess"#,
        select_lines(&[v.get(r#"tmpresult"#)].join(" "), &[r#"JAPAN"#.to_owned()])?,
    );
    if (!(v.get(r#"checksuccess"#)).is_empty()) {
        v.set(
            r#"area"#,
            replace_text(
                &select_fields(
                    &[v.get(r#"tmpresult"#)].join(" "),
                    &[r#"{print $2}"#.to_owned()],
                )?,
                &[r#"s/.*>//"#.to_owned()],
            )?,
        );
        output = decode_escapes(
            &[[
                r#"\r Radiko:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (City: "#.to_owned(),
                v.get(r#"area"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Radiko:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Unsupported"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_rakutenmagazine(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url:
                r#"https://data-cloudauthoring.magazine.rakuten.co.jp/rem_repository/////////.key"#
                    .to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Rakuten MAGAZINE:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"404"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Rakuten MAGAZINE:\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Rakuten MAGAZINE:\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed ("#.to_owned(),
            v.get(r#"result"#),
            r#")"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_rakutentvjp(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://api.tv.rakuten.co.jp/content/playinfo.json?content_id=1&device_id=1"#
                .to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Rakuten TV JP:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        map_characters(
            &json_field(
                &[v.get(r#"tmpresult"#)].join(" "),
                &r#".result.code"#.to_owned(),
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) == r#"40404030802"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Rakuten TV JP:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"40301720109"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Rakuten TV JP:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Rakuten TV JP:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Unknown (Code: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_telasa(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://api-videopass-anon.kddi-video.com/v1/playback/system_status"#
                .to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![header_pair(&format!(
                "X-Device-ID: {}",
                uuid::Uuid::new_v4().hyphenated()
            ))?],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Telasa:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"isForbidden"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"IPLocationNotAllowed"#.to_owned()],
        )?,
    );
    v.set(
        r#"isAllowed"#,
        split_fields(
            &select_lines(
                &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
                &[r#""type""#.to_owned()],
            )?,
            &[r#"-f4"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    if (!(v.get(r#"isForbidden"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Telasa:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if ((v.get(r#"isForbidden"#)).is_empty())
        && (v.get(r#"isAllowed"#) == r#"OK"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Telasa:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Telasa:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed "#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_unext(ctx: &mut Context) -> Result<String> {
    let mut request = Request::get(
        "https://cc.unext.jp/?operationName=cosmo_getPlaylistUrl&variables=%7B%22code%22%3A%22ED00440417%22%2C%22playMode%22%3A%22caption%22%2C%22bitrateLow%22%3A192%2C%22bitrateHigh%22%3Anull%2C%22validationOnly%22%3Afalse%7D&extensions=%7B%22persistedQuery%22%3A%7B%22version%22%3A1%2C%22sha256Hash%22%3A%22a2309e22a6819ff747cf9a389dd78db35fa3c386fac1d53461061ba20fa44e34%22%7D%7D",
    );
    request.timeout = 10;
    request
        .headers
        .push(header_pair("Content-Type: application/json")?);
    let body = ctx.request(request).await?;
    let parsed = serde_json::from_str::<serde_json::Value>(&body).ok();
    let status = parsed.as_ref().and_then(|root| {
        root.get("resultStatus").or_else(|| {
            root.get("data")?
                .as_object()?
                .values()
                .find_map(|value| value.get("resultStatus"))
        })
    });
    let result = match status.and_then(serde_json::Value::as_u64) {
        Some(200) if !ctx.denied => "Yes",
        Some(475) if !ctx.denied => "Web Reachable",
        Some(467) => "No",
        _ => "Unknown",
    };
    Ok(format!("U-NEXT: {result}"))
}

async fn mediaunlocktest_videomarket(ctx: &mut Context) -> Result<String> {
    // The public player page hands every visitor short-lived anonymous tokens; a free
    // trailer then reports whether playback is allowed from this exit.
    let (_, page) = reply(
        ctx,
        Request::browser("https://www.videomarket.jp/player/17588S/A17588S001999H01"),
    )
    .await?;
    let token = |name: &str| {
        let (_, rest) = page.split_once(&format!("{name}:\""))?;
        rest.split_once('"').map(|(token, _)| token.to_owned())
    };
    let (Some(visitor), Some(playing)) = (token("notLoggedInTokenPc"), token("playingAccessToken"))
    else {
        return Ok("VideoMarket: Unknown".into());
    };
    let mut request = Request::browser("https://www.videomarket.jp/graphql");
    request.method = "POST".into();
    request
        .headers
        .push(header_pair("Content-Type: application/json")?);
    request
        .headers
        .push(["Authorization".into(), format!("Bearer {visitor}")]);
    request.body = Some(
        serde_json::json!({
            "operationName": "playingToken",
            "variables": {
                "fullStoryId": "17588S001",
                "fullPackId": "A17588S001999H01",
                "qualityType": 1,
                "token": playing,
            },
            "query": "query playingToken($fullStoryId: String!, $fullPackId: String!, $qualityType: Int!, $token: String!) { playingToken(fullStoryId: $fullStoryId, fullPackId: $fullPackId, qualityType: $qualityType, token: $token) }",
        })
        .to_string(),
    );
    let (status, body) = reply(ctx, request).await?;
    let result = if body.contains("OverseasAccess") {
        "No"
    } else if status == 200
        && json_text(&body, "/data/playingToken").is_some_and(|token| !token.is_empty())
    {
        "Yes"
    } else {
        "Unknown"
    };
    Ok(format!("VideoMarket: {result}"))
}

async fn mediaunlocktest_wowow(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://mapi.wowow.co.jp/api/v1/playback/auth"#.to_owned(),
            method: r#"POST"#.to_owned(),
            headers: vec![
                [r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)],
                header_pair(&r#"Content-Type: application/json"#.to_owned())?,
            ],
            body: Some([r#"{"meta_id":81174}"#.to_owned()].join("&")),
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r WOWOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"checkfailed"#,
        json_field(
            &[v.get(r#"tmpresult"#)].join(" "),
            &r#".error.code"#.to_owned(),
        )?,
    );
    if (v.get(r#"checkfailed"#) == r#"2055"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r WOWOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"checkfailed"#) == r#"2041"#.to_owned())
        || (v.get(r#"checkfailed"#) == r#"2003"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r WOWOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r WOWOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Unknown (Code: "#.to_owned(),
                v.get(r#"checkfailed"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_aetv(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://play.aetv.com/");
    request.method = "HEAD".into();
    request.headers_only = true;
    let headers = ctx.request(request).await?;
    let country = cookie_country(&headers, "AETN-Country-Code").unwrap_or_default();
    Ok(format!("A&E TV: {}", served_in(&["US", "CA"], &country)))
}

async fn mediaunlocktest_acorntv(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://acorn.tv/");
    request.follow = true;
    let (status, body) = reply(ctx, request).await?;
    let result = if body.contains("not yet available in your country") {
        "No"
    } else if status == 200 {
        "Yes"
    } else {
        refused(status)
    };
    Ok(format!("Acorn TV: {result}"))
}

async fn mediaunlocktest_britbox(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.britbox.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{url_effective}\n"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r BritBox:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"locationnotvalidated"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        v.set(
            r#"region"#,
            split_fields(
                &[v.get(r#"tmpresult"#)].join(" "),
                &[r#"-d"#.to_owned(), r#"/"#.to_owned(), r#"-f4"#.to_owned()],
            )?,
        );
        output = decode_escapes(
            &[[
                r#"\r BritBox:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No  (Region: "#.to_owned(),
                v.get(r#"region"#).to_uppercase(),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r BritBox:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r BritBox:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_cbcgem(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.cbc.ca/g/stats/js/cbc-stats-top.js"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if ((v.get(r#"tmpresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r CBC Gem:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        split_fields(
            &split_fields(
                &replace_text(
                    &[v.get(r#"tmpresult"#)].join(" "),
                    &[r#"s/.*country":"//"#.to_owned()],
                )?,
                &[r#"-f1"#.to_owned(), r#"-d}"#.to_owned()],
            )?,
            &[r#"-f1"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) == r#"CA"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r CBC Gem:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r CBC Gem:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_crave(ctx: &mut Context) -> Result<String> {
    // A free episode whose published availability runs until 2036.
    let request = Request::browser(
        "https://capi.9c9media.com/destinations/crave_atexace/platforms/desktop/playback/contents/432735/contentPackages/625603/manifest.mpd",
    );
    let (status, body) = reply(ctx, request).await?;
    let result = if body.contains("Geo Constraint Restrictions") {
        "No"
    } else if status == 200 || body.contains("User is not authenticated") {
        // Sign-in is only requested after the region check has passed.
        "Yes"
    } else {
        "Unknown"
    };
    Ok(format!("Crave: {result}"))
}

async fn mediaunlocktest_crunchyroll(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://c.evidon.com/geo/country.js"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Crunchyroll:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Crunchyroll:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"'code':'us'"#.to_owned()],
        )?,
    );
    if ((v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Crunchyroll:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Crunchyroll:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_cwtv(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://www.cwtv.com/");
    request.follow = true;
    request.discard_body = true;
    request.writeout = "%{http_code}".into();
    let result = match ctx.request(request).await?.as_str() {
        "200" => "Yes",
        // The site answers unsupported countries with its own status code.
        "452" => "No",
        "403" => "No (Blocked)",
        _ => "Unknown",
    };
    Ok(format!("CW TV: {result}"))
}

async fn mediaunlocktest_discoveryplus(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"GetToken"#, ctx.request(Request { url: format!(r#"https://us1-prod-direct.discoveryplus.com/token?deviceId={}&realm=go&shortlived=true"#, random_id()), method: r#"GET"#.to_owned(), headers: vec![], body: None, follow: false, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"GetToken"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Discovery+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"GetToken"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Discovery+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"Token"#,
        split_fields(
            &select_lines(
                &json_field(&[v.get(r#"GetToken"#)].join(" "), &".")?,
                &[r#""token":"#.to_owned()],
            )?,
            &[r#"-f4"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    if v.get(r#"Token"#).is_empty() {
        return Ok("Discovery+: Failed (Unexpected Result)".to_owned());
    }
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://us1-prod-direct.discoveryplus.com/users/me"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[
                r#"cookie"#.to_owned(),
                [r#"st="#.to_owned(), v.get(r#"Token"#)].concat(),
            ]],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    v.set(
        r#"result"#,
        split_fields(
            &select_lines(
                &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
                &[r#"currentLocationTerritory"#.to_owned()],
            )?,
            &[r#"-f4"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    if v.get(r#"result"#).is_empty() {
        return Ok("Discovery+: Failed (Unexpected Result)".to_owned());
    }
    if (v.get(r#"result"#) == r#"us"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Discovery+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Discovery+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Discovery+:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed "#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_fubotv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"radom_num"#, random_digit());
    v.set(r#"tmpresult"#, ctx.request(Request { url: [r#"https://api.fubo.tv/appconfig/v1/homepage?platform=web&client_version=R20230310."#.to_owned(), v.get(r#"radom_num"#), r#"&nav=v02>&1"#.to_owned()].concat(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Fubo TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Fubo TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"Forbidden IP"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Fubo TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Fubo TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_fxnow(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://fxnow.fxnetworks.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r FXNOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r FXNOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"is not accessible"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r FXNOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r FXNOW:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_kbsamerican(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://vod.kbs.co.kr/index.html?source=episode&sname=vod&stype=vod&program_code=T2022-0690&program_id=PS-2022164275-01-000&broadcast_complete_yn=N&local_station_code=00&section_code=03"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r KBS American:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r KBS American:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result1"#,
        select_lines(
            &select_lines(&[v.get(r#"tmpresult"#)].join(" "), &[r#"ipck"#.to_owned()])?,
            &[r#"American\\": true"#.to_owned()],
        )?,
    );
    if ((v.get(r#"result1"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r KBS American:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r KBS American:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_kocowa(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result1"#,
        ctx.request(Request {
            url: r#"https://www.kocowa.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result1"#) == r#"000"#.to_owned()) && (v.get(r#"1"#) == r#"6"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r KOCOWA:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result1"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r KOCOWA:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (v.get(r#"result1"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r KOCOWA:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r KOCOWA:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_mathsspot(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://mathsspot.com/");
    request.follow = true;
    let (status, body) = reply(ctx, request).await?;
    let country = body
        .split_once("\"countryCode\":\"")
        .and_then(|(_, rest)| rest.get(..2))
        .unwrap_or_default();
    let result = if body.contains("FailureServiceNotInRegion") {
        with_region("No", country)
    } else if status == 200 && !country.is_empty() {
        with_region("Web Reachable", country)
    } else {
        "Unknown".into()
    };
    Ok(format!("Maths Spot: {result}"))
}

async fn mediaunlocktest_nbctv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        "onetrustresult",
        ctx.request(Request::get(
            "https://geolocation.onetrust.com/cookieconsentpub/v1/geo/location/dnsfeed",
        ))
        .await?,
    );
    if (matches_pattern(&v.get(r#"onetrustresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r NBC TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if ((v.get(r#"onetrustresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r NBC TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"onetrustresult"#)].join(" "),
            &[r#""country":"US""#.to_owned()],
        )?,
    );
    if ((v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r NBC TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r NBC TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_nflplus(ctx: &mut Context) -> Result<String> {
    // Regions without NFL+ are sent to an international partner.
    let result = final_address(
        ctx,
        "https://www.nfl.com/plus/",
        &["dazn.com", "nfl-game-pass", "nflgamepass", "gpi.nfl.com"],
    )
    .await?;
    Ok(format!("NFL+: {result}"))
}

async fn mediaunlocktest_paramountplus(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://www.paramountplus.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}_%{url_effective}\n"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: true,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Paramount+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (matches_pattern(&v.get(r#"result"#), &r#"*intl*"#.to_owned()))
        || (matches_pattern(&v.get(r#"result"#), &r#"403*"#.to_owned()))
    {
        output = decode_escapes(
            &[[
                r#"\r Paramount+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"result"#), &r#"200*"#.to_owned())) {
        v.set(
            r#"region"#,
            split_fields(
                &[v.get(r#"result"#)].join(" "),
                &[r#"-f4"#.to_owned(), r#"-d"#.to_owned(), r#"/"#.to_owned()],
            )?,
        );
        if ((v.get(r#"region"#)).is_empty()) {
            output = decode_escapes(
                &[[
                    r#"\r Paramount+:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes (Region: US)"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        } else {
            output = decode_escapes(
                &[[
                    r#"\r Paramount+:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes (Region: "#.to_owned(),
                    v.get(r#"region"#).to_uppercase(),
                    r#")"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
            return Ok(output);
        }
    } else {
        output = decode_escapes(
            &[[
                r#"\r Paramount+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unknown Resp)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Paramount+:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_peacocktv(ctx: &mut Context) -> Result<String> {
    let result = final_address(ctx, "https://www.peacocktv.com/", &["unavailable"]).await?;
    Ok(format!("Peacock TV: {result}"))
}

async fn mediaunlocktest_philo(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://content-us-east-2-fastly-b.www.philo.com/geo"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Philo:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Philo:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        replace_text(
            &select_fields(
                &split_fields(
                    &select_lines(
                        &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
                        &[r#""status":"#.to_owned()],
                    )?,
                    &[r#"-f1"#.to_owned(), r#"-d,"#.to_owned()],
                )?,
                &[r#"{print $2}"#.to_owned()],
            )?,
            &[r#"s/"//g"#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) == r#"FAIL"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Philo:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"SUCCESS"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Philo:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Philo:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_plutotv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://pluto.tv/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{url_effective}\n"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Pluto TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"thanks-for-watching"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Pluto TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Pluto TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Pluto TV:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_slingtv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://p-geo.movetv.com/geo"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Rakuten TV JP:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"is_restricted"#,
        map_characters(
            &json_field(
                &[v.get(r#"tmpresult"#)].join(" "),
                &r#".ip_restricted"#.to_owned(),
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    v.set(
        r#"region"#,
        map_characters(
            &json_field(
                &[v.get(r#"tmpresult"#)].join(" "),
                &r#".country"#.to_owned(),
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    if (v.get(r#"is_restricted"#) == r#"true"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Sling TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No  (Region: "#.to_owned(),
                v.get(r#"region"#).to_uppercase(),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Sling TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: "#.to_owned(),
                v.get(r#"region"#).to_uppercase(),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_shudder(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.shudder.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Shudder:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"not available"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Shudder:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Shudder:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_starz(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser(
        "https://www.starz.com/sapi/header/v1/starz/us/09b397fc9eb64d5080687fc8a218775b",
    );
    request
        .headers
        .push(header_pair("Referer: https://www.starz.com/us/en/")?);
    let (status, authorization) = reply(ctx, request).await?;
    if status != 200 {
        return Ok(format!("Starz: {}", refused(status)));
    }
    let mut request = Request::browser("https://auth.starz.com/api/v4/User/geolocation");
    request.headers.push([
        "AuthTokenAuthorization".into(),
        authorization.trim().to_owned(),
    ]);
    let (status, body) = reply(ctx, request).await?;
    let flag = |name: &str| {
        serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|reply| reply.get(name)?.as_bool())
    };
    let result = match (
        flag("isAllowedAccess"),
        flag("isAllowedCountry"),
        flag("isKnownProxy"),
    ) {
        (Some(true), Some(true), Some(false)) => "Yes",
        (Some(false), ..) | (_, Some(false), _) => "No",
        _ => refused(status),
    };
    Ok(format!("Starz: {result}"))
}

async fn mediaunlocktest_tlcgo(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        "onetrustresult",
        ctx.request(Request::get(
            "https://geolocation.onetrust.com/cookieconsentpub/v1/geo/location/dnsfeed",
        ))
        .await?,
    );
    v.set(
        r#"onetrustresult"#,
        ctx.request(Request {
            url: r#"https://geolocation.onetrust.com/cookieconsentpub/v1/geo/location/dnsfeed"#
                .to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"1"#) == r#"6"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r TLC GO:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"onetrustresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r TLC GO:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if ((v.get(r#"onetrustresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r TLC GO:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"onetrustresult"#)].join(" "),
            &[r#""country":"US""#.to_owned()],
        )?,
    );
    if ((v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r TLC GO:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r TLC GO:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_tubitv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://tubitv.com"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{url_effective}\n"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Tubi TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"gdpr.tubi.tv"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Tubi TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r Tubi TV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_directvgo(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://www.directvgo.com/ar/home");
    request.method = "HEAD".into();
    request.headers_only = true;
    let headers = ctx.request(request).await?;
    let country = headers
        .lines()
        .find_map(|line| line.strip_prefix("x-user-country:"))
        .unwrap_or_default()
        .trim();
    let served = ["AR", "CL", "CO", "EC", "MX", "PE", "UY"];
    Ok(format!("DirecTV Go: {}", served_in(&served, country)))
}

async fn mediaunlocktest_amediateka(ctx: &mut Context) -> Result<String> {
    let result = final_address(ctx, "https://www.amediateka.ru/", &["unavailable"]).await?;
    Ok(format!("Amediateka: {result}"))
}

async fn mediaunlocktest_bbciplayer(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://open.live.bbc.co.uk/mediaselector/6/select/version/2.0/mediaset/pc/vpid/bbc_one_london/format/json/jsfunc/JS_callbacks0"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (v.get(r#"tmpresult"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r BBC iPLAYER:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (!(v.get(r#"tmpresult"#)).is_empty()) {
        v.set(
            r#"result"#,
            select_lines(
                &[v.get(r#"tmpresult"#)].join(" "),
                &[r#"geolocation"#.to_owned()],
            )?,
        );
        if (!(v.get(r#"result"#)).is_empty()) {
            output = decode_escapes(
                &[[
                    r#"\r BBC iPLAYER:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Red"#),
                    r#"No"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        } else {
            output = decode_escapes(
                &[[
                    r#"\r BBC iPLAYER:\t\t\t\t"#.to_owned(),
                    v.get(r#"Font_Green"#),
                    r#"Yes"#.to_owned(),
                    v.get(r#"Font_Suffix"#),
                    r#"\n"#.to_owned(),
                ]
                .concat()]
                .join(" "),
            );
        }
    } else {
        output = decode_escapes(
            &[[
                r#"\r BBC iPLAYER:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_canalplus(ctx: &mut Context) -> Result<String> {
    let result = final_address(
        ctx,
        "https://boutique-tunnel.canalplus.com/",
        &["other-country-blocking", "othercountry"],
    )
    .await?;
    Ok(format!("Canal+: {result}"))
}

async fn mediaunlocktest_channel4(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://www.channel4.com/simulcast/channels/C4"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Channel 4:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Channel 4:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Channel 4:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_discoveryplusuk(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://www.discoveryplus.com/gb");
    request.headers_only = true;
    request.writeout = "\n%{http_code}".into();
    let headers = ctx.request(request).await?;
    let country = cookie_country(&headers, "countryCode").unwrap_or_default();
    let result = if country == "GB" && headers.ends_with("\n403") {
        refused(403).to_owned()
    } else {
        served_in(&["GB"], &country)
    };
    Ok(format!("Discovery+ UK: {result}"))
}

async fn mediaunlocktest_eurosport(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://www.eurosport.com/"#.to_owned(),
            method: r#"HEAD"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: false,
            headers_only: true,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Eurosports Region:\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"region"#,
        select_lines(
            &select_lines(
                &[v.get(r#"result"#)].join(" "),
                &[r#"eurosport_country_code"#.to_owned()],
            )?,
            &[
                r#"-Eo"#.to_owned(),
                r#"eurosport_country_code=.."#.to_owned(),
            ],
        )?,
    );
    output = decode_escapes(
        &[[
            r#"\r Eurosports Region:\t\t\t"#.to_owned(),
            v.get(r#"Font_Green"#),
            slice_text(&v.get(r#"region"#), -2, None),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_francetv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://geo-info.ftven.fr/ws/edgescape.json"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r France.tv:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"region"#,
        map_characters(
            &json_field(
                &[v.get(r#"tmpresult"#)].join(" "),
                &r#".reponse.geo_info.country_code"#.to_owned(),
            )?,
            &[r#"-d"#.to_owned(), r#"""#.to_owned()],
        )?,
    );
    if (v.get(r#"region"#) == r#"FR"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r France.tv:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: "#.to_owned(),
                v.get(r#"region"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r France.tv:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No   (Region: "#.to_owned(),
                v.get(r#"region"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r France.tv:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_itvhub(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://simulcast.itv.com/playlist/itvonline/ITV"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r ITV Hub:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"404"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r ITV Hub:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r ITV Hub:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r ITV Hub:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unexpected Result: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_megogotv(ctx: &mut Context) -> Result<String> {
    // Playback now asks every visitor for a browser check, so only the site is confirmed.
    let mut request = Request::browser("https://megogo.net/en");
    request.follow = true;
    request.discard_body = true;
    let result = match reply(ctx, request).await?.0 {
        200 => "Web Reachable",
        451 => "No",
        status => refused(status),
    };
    Ok(format!("Megogo TV: {result}"))
}

async fn mediaunlocktest_movistarplus(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://contratar.movistarplus.es/");
    request.follow = true;
    request.discard_body = true;
    let result = match reply(ctx, request).await?.0 {
        200 => "Web Reachable",
        status => refused(status),
    };
    Ok(format!("Movistar+: {result}"))
}

async fn mediaunlocktest_npo_start_plus(ctx: &mut Context) -> Result<String> {
    let request =
        Request::browser("https://npo.nl/start/api/domain/player-token?productId=BV_101410466");
    let (_, body) = reply(ctx, request).await?;
    // Every visitor receives a token for this programme; the player then checks the location.
    let Some(token) = json_text(&body, "/jwt") else {
        return Ok("NPO Start Plus: Unknown".into());
    };
    let mut request = Request::browser("https://prod.npoplayer.nl/stream-link");
    request.method = "POST".into();
    request
        .headers
        .push(header_pair("Content-Type: application/json")?);
    request.headers.push(["Authorization".into(), token]);
    request.body = Some(
        serde_json::json!({
            "profileName": "dash",
            "drmType": "widevine",
            "referrerUrl": "https://npo.nl/start",
        })
        .to_string(),
    );
    let result = match reply(ctx, request).await?.0 {
        200 => "Yes",
        451 => "No",
        _ => "Unknown",
    };
    Ok(format!("NPO Start Plus: {result}"))
}

async fn mediaunlocktest_raiplay(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://mediapolisvod.rai.it/relinker/relinkerServlet.htm?cont=VxXwi7UcqjApssSlashbjsAghviAeeqqEEqualeeqqEEqual&output=64"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: false, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if ((v.get(r#"tmpresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Rai Play:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"no_available"#.to_owned()],
        )?,
    );
    if (!(v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r Rai Play:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Rai Play:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_rakutentv(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser(
        "https://gizmo.rakuten.tv/v3/me/start?device_identifier=web&device_stream_audio_quality=2.0&device_stream_hdr_type=NONE&device_stream_video_quality=FHD",
    );
    request.follow = true;
    let (_, body) = reply(ctx, request).await?;
    let result = match json_text(&body, "/errors/0/code").as_deref() {
        Some("exception.forbidden_market") => "No",
        // Served markets go on to ask for the player details that this check leaves out.
        Some("exception.missing_device_metadata") => "Yes",
        _ => "Unknown",
    };
    Ok(format!("Rakuten TV: {result}"))
}

async fn mediaunlocktest_sky_ch(ctx: &mut Context) -> Result<String> {
    // The site opens everywhere now, so reaching it no longer proves that it can be watched.
    let result = final_address(ctx, "https://sky.ch/", &["out-of-country"]).await?;
    let result = if result == "Yes" {
        "Web Reachable"
    } else {
        result
    };
    Ok(format!("SKY CH: {result}"))
}

async fn mediaunlocktest_skygo(ctx: &mut Context) -> Result<String> {
    // The sign-in page opens in every region, so it only shows that Sky answers.
    let mut request = Request::browser(
        "https://skyid.sky.com/authorise/skygo?response_type=token&client_id=sky&appearance=compact&redirect_uri=skygo://auth",
    );
    request.follow = true;
    request.discard_body = true;
    let result = match reply(ctx, request).await?.0 {
        200 => "Web Reachable",
        status => refused(status),
    };
    Ok(format!("Sky Go: {result}"))
}

async fn mediaunlocktest_skyshowtime(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://www.skyshowtime.com/"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)], header_pair(&r#"accept: text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.9"#.to_owned())?], body: None, follow: false, headers_only: false, include_headers: true, fail_status: true, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r SkyShowTime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result1"#,
        select_fields(
            &take_lines(
                &select_lines(
                    &[v.get(r#"tmpresult"#)].join(" "),
                    &[r#"-i"#.to_owned(), r#"^location:"#.to_owned()],
                )?,
                &[r#"-1"#.to_owned()],
            )?,
            &[r#"{print $2}"#.to_owned()],
        )?,
    );
    if (matches_pattern(&v.get(r#"result1"#), &r#"*where-can-i-stream*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r SkyShowTime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        v.set(
            r#"region1"#,
            map_characters(
                &replace_text(
                    &[v.get(r#"result1"#)].join(" "),
                    &[
                        r#"s#https://www.skyshowtime.com/\([0-9a-zA-Z][0-9a-zA-Z]\)?\r#\1#i"#
                            .to_owned(),
                    ],
                )?,
                &[r#"[:lower:]"#.to_owned(), r#"[:upper:]"#.to_owned()],
            )?,
        );
        output = decode_escapes(
            &[[
                r#"\r SkyShowTime:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes (Region: "#.to_owned(),
                v.get(r#"region1"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_viaplay(ctx: &mut Context) -> Result<String> {
    // Served countries are redirected to viaplay.<country> or viaplay.com/<country>/.
    let mut request = Request::get("https://viaplay.com/");
    request
        .headers
        .push(["user-agent".into(), Variables::new().get("UA_Browser")]);
    request.discard_body = true;
    request.writeout = "%{http_code} %{redirect_url}".into();
    let response = ctx.request(request).await?;
    let region = response.split_once(' ').and_then(|(status, target)| {
        if !matches!(status, "301" | "302" | "307" | "308") {
            return None;
        }
        let target = target.strip_prefix("https://viaplay.")?;
        let region = target.strip_prefix("com/").unwrap_or(target);
        crate::countries::country_code(&region.split('/').next()?.to_ascii_uppercase())
    });
    let result = match region {
        Some(region) => format!("Yes (Region: {region})"),
        None if response.starts_with("403 ") => "No".into(),
        None => "Unknown".into(),
    };
    Ok(format!("Viaplay: {result}"))
}

async fn mediaunlocktest_zdf(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://ssl.zdf.de/geo/de/geo.txt/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Dalvik"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r ZDF: \t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"404"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r ZDF: \t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r ZDF: \t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r ZDF: \t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unexpected Result: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_abciview(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://api.iview.abc.net.au/v2/show/abc-kids-live-stream/video/LS1604H001S00?embed=highlightVideo,selectedSeries"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![], body: None, follow: false, headers_only: false, include_headers: false, fail_status: false, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if ((v.get(r#"tmpresult"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r ABC iView:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        select_lines(
            &[v.get(r#"tmpresult"#)].join(" "),
            &[r#"unavailable outside Australia"#.to_owned()],
        )?,
    );
    if ((v.get(r#"result"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r ABC iView:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r ABC iView:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_channel10(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://e410fasadvz.global.ssl.fastly.net/geo"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Channel 10:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Channel 10:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        split_fields(
            &select_fields(
                &select_lines(
                    &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
                    &[r#"allow"#.to_owned()],
                )?,
                &[r#"{print $2}"#.to_owned()],
            )?,
            &[r#"-f1"#.to_owned(), r#"-d,"#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) == r#"false"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Channel 10:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"true"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Channel 10:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Channel 10:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed (Network Connection)"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_channel9(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://login.nine.com.au");
    request.follow = true;
    let (status, body) = reply(ctx, request).await?;
    let result = if body.contains("Geoblock") {
        "No"
    } else if status == 200 {
        "Yes"
    } else {
        "Unknown"
    };
    Ok(format!("Channel 9: {result}"))
}

async fn mediaunlocktest_docplay(ctx: &mut Context) -> Result<String> {
    let result = web_page(ctx, "https://www.docplay.com/subscribe", &["geoblocked"]).await?;
    Ok(format!("Docplay: {result}"))
}

async fn mediaunlocktest_sbsondemand(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"tmpresult"#,
        ctx.request(Request {
            url: r#"https://www.sbs.com.au/api/v3/network?context=odwebsite"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: false,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r SBS on Demand:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result"#,
        split_fields(
            &select_lines(
                &json_field(&[v.get(r#"tmpresult"#)].join(" "), &".")?,
                &[r#"country_code"#.to_owned()],
            )?,
            &[r#"-f4"#.to_owned(), r#"-d""#.to_owned()],
        )?,
    );
    if (v.get(r#"result"#) == r#"AU"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r SBS on Demand:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r SBS on Demand:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r SBS on Demand:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed "#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    return Ok(output);
    Ok(output)
}

async fn mediaunlocktest_skygonz(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://linear-s.stream.skyone.co.nz/sky-sport-1.mpd"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r SkyGo NZ:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r SkyGo NZ:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r SkyGo NZ:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r SkyGo NZ:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_threenow(ctx: &mut Context) -> Result<String> {
    // The live channel manifest is only signed by the player. Unsigned requests from New Zealand
    // pass the region filter and are rejected as malformed, other regions are refused earlier.
    let mut request = Request::get(
        "https://sky-three-lsai-prod.fullscreen.nz/v1/master/db5eac5fd0a381d9ac535832f897ecd44a6f32c9/sky-three-prod-v1/index.m3u8",
    );
    request.writeout = "\n%{http_code}".into();
    let response = ctx.request(request).await?;
    let result = match response.rsplit_once('\n') {
        Some((body, "200")) if body.starts_with("#EXTM3U") => "Yes",
        Some((body, "400")) if body.contains("Malformed playback request") => "Yes",
        Some((_, "403")) => "No",
        _ => "Unknown",
    };
    Ok(format!("ThreeNow: {result}"))
}

async fn mediaunlocktest_afreeca(ctx: &mut Context) -> Result<String> {
    // A public recording from the official ASL channel that is not scheduled for deletion.
    let mut request = Request::get("https://api.m.sooplive.com/station/video/a/view");
    request.method = "POST".into();
    request
        .headers
        .push(["user-agent".into(), Variables::new().get("UA_Browser")]);
    request.body = Some("nTitleNo=39472092&nApiLevel=10&nPlaylistIdx=0".into());
    let body = ctx.request(request).await?;
    let response: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    let data = &response["data"];
    let playable = response["result"] == 1
        && data["media_exception"]["code"] == 1
        && data["files"]
            .as_array()
            .is_some_and(|files| !files.is_empty());
    let result = match (playable, data["country"].as_str()) {
        (true, Some(region)) if !region.is_empty() => format!("Yes (Region: {region})"),
        (true, _) => "Yes".into(),
        _ => "Unknown".into(),
    };
    Ok(format!("SOOP: {result}"))
}

async fn mediaunlocktest_coupangplay(ctx: &mut Context) -> Result<String> {
    let result = web_page(ctx, "https://www.coupangplay.com/", &["/not-available"]).await?;
    Ok(format!("Coupang Play: {result}"))
}

async fn mediaunlocktest_kbsdomestic(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"tmpresult"#, ctx.request(Request { url: r#"https://vod.kbs.co.kr/index.html?source=episode&sname=vod&stype=vod&program_code=T2022-0690&program_id=PS-2022164275-01-000&broadcast_complete_yn=N&local_station_code=00&section_code=03"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: false, timeout: 10, writeout: String::new(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r KBS Domestic:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"tmpresult"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r KBS Domestic:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    v.set(
        r#"result1"#,
        select_lines(
            &select_lines(&[v.get(r#"tmpresult"#)].join(" "), &[r#"ipck"#.to_owned()])?,
            &[r#"Domestic\\": true"#.to_owned()],
        )?,
    );
    if ((v.get(r#"result1"#)).is_empty()) {
        output = decode_escapes(
            &[[
                r#"\r KBS Domestic:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r KBS Domestic:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_pandatv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result1"#,
        ctx.request(Request {
            url: r#"https://api.pandalive.co.kr/v1/live/play"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result1"#) == r#"000"#.to_owned()) && (v.get(r#"1"#) == r#"6"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r PandaTV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result1"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r PandaTV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (v.get(r#"result1"#) == r#"400"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r PandaTV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result1"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r PandaTV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r PandaTV:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Unknown (Code: "#.to_owned(),
                v.get(r#"result1"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_bein_sports(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(r#"result"#, ctx.request(Request { url: r#"https://d6m3sfa7e58z5.cloudfront.net/out/v1/3b0660e05eed4d769521eb0275aab3ab/index.mpd"#.to_owned(), method: r#"GET"#.to_owned(), headers: vec![], body: None, follow: true, headers_only: false, include_headers: false, fail_status: true, discard_body: true, timeout: 10, writeout: r#"%{http_code}"#.to_owned(), cookie_store: false, cookie_load: false, retries: 0, tls13: false }).await?);
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r beIN Sports:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r beIN Sports:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else if (v.get(r#"result"#) == r#"403"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r beIN Sports:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    } else {
        output = decode_escapes(
            &[[
                r#"\r beIN Sports:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unexpected Result: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
    }
    Ok(output)
}

async fn mediaunlocktest_galaxyplay(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://api.glxplay.io/account/device/new"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"*curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Galaxy Play:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"result"#), &r#"*curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Galaxy Play:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (matches_pattern(&v.get(r#"result"#), &r#"*495*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Galaxy Play:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Galaxy Play:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Galaxy Play:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_mewatch(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser(
        "https://cdn.mewatch.sg/api/items/97098/videos?delivery=stream%2Cprogressive&ff=idp%2Cldp%2Crpt%2Ccd&lang=en&resolution=External&segments=all",
    );
    request.follow = true;
    let (status, body) = reply(ctx, request).await?;
    let result = if body.contains("location that is not permitted") {
        "No"
    } else if status == 200 {
        "Yes"
    } else {
        "Unknown"
    };
    Ok(format!("meWATCH: {result}"))
}

async fn mediaunlocktest_mxplayer(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://www.mxplayer.in/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: false,
            timeout: 10,
            writeout: String::new(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"*curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r MXPlayer:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"result"#), &r#"*curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r MXPlayer:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (matches_pattern(
        &v.get(r#"result"#),
        &r#"*We are currently not available in your region*"#.to_owned(),
    )) {
        output = decode_escapes(
            &[[
                r#"\r MXPlayer:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r MXPlayer:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r MXPlayer:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_sonyliv(ctx: &mut Context) -> Result<String> {
    // The site issues an anonymous token to every visitor and then answers with their country.
    const API: &str = "https://apiv2.sonyliv.com/AGL";
    let request = Request::browser(&format!("{API}/1.4/A/ENG/WEB/ALL/GETTOKEN"));
    let (_, body) = reply(ctx, request).await?;
    let Some(token) = json_text(&body, "/resultObj") else {
        return Ok("SonyLiv: Unknown".into());
    };
    let visitor = |url: String| {
        let mut request = Request::browser(&url);
        request.headers.extend([
            ["security_token".to_owned(), token.clone()],
            ["referer".to_owned(), "https://www.sonyliv.com/".to_owned()],
        ]);
        request
    };
    let request = visitor(format!("{API}/1.4/A/ENG/WEB/ALL/USER/ULD"));
    let (_, body) = reply(ctx, request).await?;
    if body.contains("EPDblocked") {
        return Ok("SonyLiv: No (VPN Detected)".into());
    }
    let Some(country) = json_text(&body, "/resultObj/country_code") else {
        return Ok("SonyLiv: Unknown".into());
    };
    let request = visitor(format!(
        "{API}/3.8/A/ENG/WEB/{country}/ALL/CONTENT/VIDEOURL/VOD/1000045427/prefetch"
    ));
    let (_, body) = reply(ctx, request).await?;
    let result = match json_text(&body, "/resultCode").as_deref() {
        _ if body.contains("EPDblocked") => "No (VPN Detected)".into(),
        Some("OK") => with_region("Yes", &country),
        Some("KO") => with_region("No", &country),
        _ => "Unknown".into(),
    };
    Ok(format!("SonyLiv: {result}"))
}

async fn mediaunlocktest_starhubtvplus(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://ucdn.starhubgo.com/bpk-tv/HubSensasiHD/output/manifest.mpd"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![[r#"user-agent"#.to_owned(), v.get(r#"UA_Browser"#)]],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: false,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned()))
        && (v.get(r#"1"#) == r#"6"#.to_owned())
    {
        output = decode_escapes(
            &[[
                r#"\r Starhub TV+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"IPv6 Not Support"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (matches_pattern(&v.get(r#"result"#), &r#"curl*"#.to_owned())) {
        output = decode_escapes(
            &[[
                r#"\r Starhub TV+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r Starhub TV+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r Starhub TV+:\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    output = decode_escapes(
        &[[
            r#"\r Starhub TV+:\t\t\t\t"#.to_owned(),
            v.get(r#"Font_Red"#),
            r#"Failed"#.to_owned(),
            v.get(r#"Font_Suffix"#),
            r#"\n"#.to_owned(),
        ]
        .concat()]
        .join(" "),
    );
    Ok(output)
}

async fn mediaunlocktest_zee5(ctx: &mut Context) -> Result<String> {
    // The website rejects hosting networks outright; its public location service does not.
    let (_, body) = reply(ctx, Request::browser("https://xtra.zee5.com/country")).await?;
    let country = json_text(&body, "/country_code").unwrap_or_else(|| "Unknown".into());
    Ok(format!("Zee5: {country}"))
}

async fn mediaunlocktest_dstv(ctx: &mut Context) -> Result<String> {
    let mut v = Variables::new();
    let mut output = String::new();
    v.set(
        r#"result"#,
        ctx.request(Request {
            url: r#"https://now.dstv.com/"#.to_owned(),
            method: r#"GET"#.to_owned(),
            headers: vec![],
            body: None,
            follow: true,
            headers_only: false,
            include_headers: false,
            fail_status: true,
            discard_body: true,
            timeout: 10,
            writeout: r#"%{http_code}"#.to_owned(),
            cookie_store: false,
            cookie_load: false,
            retries: 0,
            tls13: false,
        })
        .await?,
    );
    if (v.get(r#"result"#) == r#"000"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r DStv:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Network Connection)"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"200"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r DStv:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Green"#),
                r#"Yes"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else if (v.get(r#"result"#) == r#"451"#.to_owned()) {
        output = decode_escapes(
            &[[
                r#"\r DStv:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"No"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    } else {
        output = decode_escapes(
            &[[
                r#"\r DStv:\t\t\t\t\t"#.to_owned(),
                v.get(r#"Font_Red"#),
                r#"Failed (Unexpected Result: "#.to_owned(),
                v.get(r#"result"#),
                r#")"#.to_owned(),
                v.get(r#"Font_Suffix"#),
                r#"\n"#.to_owned(),
            ]
            .concat()]
            .join(" "),
        );
        return Ok(output);
    }
    Ok(output)
}

async fn mediaunlocktest_beinconnect(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser(
        "https://proxies.bein-mena-production.eu-west-2.tuc.red/proxy/availableOffers",
    );
    request.follow = true;
    request.discard_body = true;
    let result = match reply(ctx, request).await?.0 {
        // The service answers served regions, even though it no longer accepts this method.
        200 | 500 => "Yes",
        451 => "No",
        _ => "Unknown",
    };
    Ok(format!("Bein Sports Connect: {result}"))
}

/// The place Google shows for this exit, such as `California, USA`.
async fn google_location(ctx: &mut Context) -> Result<String> {
    let mut request = Request::browser("https://gemini.google.com/_/BardChatUi/data/batchexecute");
    request.method = "POST".into();
    request.headers.push(header_pair("accept-language: en-US")?);
    request.body = Some(r#"f.req=[[["K4WWud","[[0],[\"en-US\"]]",null,"generic"]]]"#.to_owned());
    let (_, body) = reply(ctx, request).await?;
    let place = body
        .lines()
        .filter(|line| line.contains("K4WWud"))
        .find_map(|line| {
            let reply: serde_json::Value = serde_json::from_str(line).ok()?;
            let inner: serde_json::Value = serde_json::from_str(reply[0][2].as_str()?).ok()?;
            inner[0][0].as_str().map(str::to_owned)
        })
        .filter(|place| !place.trim().is_empty());
    let Some(place) = place else {
        return Ok("Unknown".into());
    };
    let country = place.rsplit(',').next().unwrap_or_default().trim();
    let country = match country {
        "USA" => "US",
        "UK" => "GB",
        "Hong Kong" => "HK",
        "Macao" | "Macau" => "MO",
        "Türkiye" => "TR",
        name => crate::countries::country_code(name).unwrap_or_default(),
    };
    Ok(with_region(&place, country))
}

/// Sends the request and separates the final status (0 without a response) from the body.
async fn reply(ctx: &mut Context, mut request: Request) -> Result<(u16, String)> {
    request.writeout = "\n%{http_code}".into();
    let mut body = ctx.request(request).await?;
    let status = body.split_off(body.rfind('\n').unwrap_or(0));
    Ok((status.trim().parse().unwrap_or(0), body))
}

fn json_text(body: &str, pointer: &str) -> Option<String> {
    let reply: serde_json::Value = serde_json::from_str(body).ok()?;
    reply.pointer(pointer)?.as_str().map(str::to_owned)
}

fn with_region(result: &str, country: &str) -> String {
    if country.is_empty() {
        result.to_owned()
    } else {
        format!("{result} (Region: {country})")
    }
}

fn served_in(countries: &[&str], country: &str) -> String {
    if country.is_empty() {
        "Unknown".into()
    } else if countries.contains(&country) {
        with_region("Yes", country)
    } else {
        with_region("No", country)
    }
}

fn refused(status: u16) -> &'static str {
    if status == 403 {
        "No (Blocked)"
    } else {
        "Unknown"
    }
}

/// The two-letter country at the start of a cookie set by the site's edge network.
fn cookie_country(headers: &str, name: &str) -> Option<String> {
    headers
        .lines()
        .filter_map(|line| line.strip_prefix("set-cookie:"))
        .flat_map(|cookie| cookie.split(';'))
        .filter_map(|part| part.trim().strip_prefix(name)?.strip_prefix('='))
        .filter_map(|value| value.get(..2))
        .find(|value| value.bytes().all(|byte| byte.is_ascii_uppercase()))
        .map(str::to_owned)
}

/// For sites whose page opens in every country, so it says nothing about playback.
async fn web_page(ctx: &mut Context, url: &str, unavailable: &[&str]) -> Result<&'static str> {
    Ok(match final_address(ctx, url, unavailable).await? {
        "Yes" => "Web Reachable",
        result => result,
    })
}

/// Follows the site to its final address; only a normal page there counts as available.
async fn final_address(ctx: &mut Context, url: &str, unavailable: &[&str]) -> Result<&'static str> {
    let mut request = Request::browser(url);
    request.follow = true;
    request.discard_body = true;
    request.writeout = "%{http_code} %{url_effective}".into();
    let response = ctx.request(request).await?;
    let (status, address) = response.split_once(' ').unwrap_or_default();
    Ok(if unavailable.iter().any(|part| address.contains(part)) {
        "No"
    } else if status == "200" {
        "Yes"
    } else {
        refused(status.parse().unwrap_or(0))
    })
}
