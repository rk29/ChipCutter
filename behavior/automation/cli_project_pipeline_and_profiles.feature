@automation
Feature: Command-Line Project Authoring, Custom Machine and Post Profiles, and CAM Pipeline Verification
  As a CNC Machinist
  I want to manage projects, shared keep-outs, custom machine and post profiles, and CAM pipeline verification commands from the command-line
  So that automated CAM workflows and shop profile management produce verifiable terminal and JSON outputs

  Scenario: Command-line project new creates a pure-2D project manifest
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run project command new-pure-2d via the command-line
    Then the command-line confirms project command new-pure-2d

  Scenario: Command-line project set-properties persists material updates
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run project command set-material-al6061 via the command-line
    Then the command-line confirms project command set-material-al6061

  Scenario: Command-line project save writes a canonical schema-version-1 manifest
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run project command canonical-save via the command-line
    Then the command-line confirms project command canonical-save

  Scenario: Command-line machine swap dry-run previews changes in human-readable format
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run project command machine-swap-dry-run via the command-line
    Then the command-line confirms project command machine-swap-dry-run

  Scenario: Command-line machine swap applies target machine generic
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run project command machine-swap-apply via the command-line
    Then the command-line confirms project command machine-swap-apply

  Scenario: Command-line shared keep-out add authors a named region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run project command keepout-add-box via the command-line
    Then the command-line confirms project command keepout-add-box

  Scenario: Command-line shared keep-out edit updates clearance on an existing region
    Given a variable "radial_clearance" with an arbitrary value between 1.0 and 4.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a shared box keep-out region exists in the project
    When I edit the shared box keep-out radial clearance to $radial_clearance mm via the command-line
    Then the shared box keep-out region persists radial clearance $radial_clearance mm

  Scenario: Command-line shared keep-out apply-to-setup links an existing region to setup 0
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a shared box keep-out region exists in the project
    When I run project command keepout-apply-setup via the command-line
    Then the command-line confirms project command keepout-apply-setup

  Scenario: Command-line shared keep-out remove deletes an existing region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a shared box keep-out region exists in the project
    When I run project command keepout-remove-box via the command-line
    Then the command-line confirms project command keepout-remove-box

  Scenario Outline: Command-line custom <domain> profile clone creates an editable profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run custom <domain> profile clone via the command-line
    Then the command-line confirms custom <domain> profile clone

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile edit updates profile settings
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom <domain> profile has been cloned via the command-line
    When I run custom <domain> profile edit via the command-line
    Then the command-line confirms custom <domain> profile edit

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile export writes a profile file to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom <domain> profile has been cloned via the command-line
    When I run custom <domain> profile export via the command-line
    Then the command-line confirms custom <domain> profile export

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile delete removes an existing custom profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom <domain> profile has been cloned via the command-line
    When I run custom <domain> profile delete via the command-line
    Then the command-line confirms custom <domain> profile delete

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile import installs an exported profile file
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an exported custom <domain> profile file exists on disk
    When I run custom <domain> profile import via the command-line
    Then the command-line confirms custom <domain> profile import

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line built-in <domain> profile rejects direct edits
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt built-in <domain> profile edit via the command-line
    Then the command-line mutation on the built-in <domain> profile exits non-zero

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line built-in <domain> profile rejects deletion
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt built-in <domain> profile delete via the command-line
    Then the command-line mutation on the built-in <domain> profile exits non-zero

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario: Command-line filtered toolpath generation exports a schema-version-1 CL-data bundle
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run filtered command-line toolpath generation with CL-data export
    Then the command-line generate JSON reports passed true
    And the command-line generate writes a schema version 1 CL-data bundle

  Scenario Outline: Command-line CAD inspection reports <format> metadata
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    When I inspect a <format> file via the command-line
    Then the command-line inspect JSON reports kind <format>

    Examples:
      | format    |
      | step      |
      | mesh      |
      | vector-2d |

  Scenario: Command-line strict machinability advisor exits non-zero on an aggressive operation
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation has aggressive cutting parameters
    When I run pipeline command advisor-strict-check via the command-line
    Then the command-line confirms pipeline command advisor-strict-check

  Scenario: Command-line machinability advisor auto-fix applies corrective overrides
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation has aggressive cutting parameters
    When I run pipeline command advisor-auto-fix via the command-line
    Then the command-line confirms pipeline command advisor-auto-fix

  Scenario: Command-line cutter reach analysis reports tool diameter and setup metadata
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line reach analysis for an operation and an oversized short tool
    Then the command-line reach JSON reports a positive tool diameter
    And the command-line reach JSON reports a non-empty setup ID

  Scenario: Command-line standalone G-code verification checks stock bounds, cylindrical stock, and tool overrides
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run standalone G-code verification across box bounds, cylindrical stock, and tool overrides via the command-line
    Then the command-line verification reports passed true across stock shapes
    And the command-line verification exports a final stock STL

  Scenario: Command-line standalone G-code verification fails strict mode on a rapid crash
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    When I run pipeline command verify-gcode-strict-crash via the command-line
    Then the command-line confirms pipeline command verify-gcode-strict-crash

  Scenario: Command-line project validation reports toolpath generation and cutting physics
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line project validation with toolpath generation and cutting physics
    Then the command-line validation outputs report Validation PASSED
    And the command-line validation JSON includes a physics summary

  Scenario: Command-line project validation rejects a dangling tool reference
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation references a missing tool ID
    When I run pipeline command validate-missing-tool via the command-line
    Then the command-line confirms pipeline command validate-missing-tool

  Scenario: Command-line project validation rejects an aggressive cut under strict physics
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation has aggressive cutting parameters
    When I run pipeline command validate-strict-physics via the command-line
    Then the command-line confirms pipeline command validate-strict-physics

  Scenario: Command-line tri-dexel stock simulation reports ray probes, smooth preview, and surface finish metrology
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line tri-dexel stock simulation with metrology probes
    Then the command-line tri-dexel simulation reports hit ray probes
    And the command-line simulation reports smooth preview metrics
    And the command-line tri-dexel simulation reports surface finish metrics
    And the command-line simulation exports a final stock STL

  Scenario: Command-line heightmap stock simulation reports ray probes and smooth preview metrics
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line heightmap stock simulation with metrology probes
    Then the command-line heightmap simulation reports hit ray probes
    And the command-line simulation reports smooth preview metrics

  Scenario: Command-line cumulative carryover build exports G-code summaries for multi-setup projects
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I build multi-setup carryover G-code via the command-line
    Then the command-line build prints Build SUCCEEDED
    And the command-line build writes a build summary with at least 2 files

  Scenario: Command-line associative STEP reload rebinds setups in place
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run in-place associative STEP reload via the command-line
    Then the command-line reload prints Associative STEP Reload
    And the command-line reload JSON reports passed true

  Scenario: Command-line portable bundle pack writes a chipz archive to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run pipeline command bundle-pack via the command-line
    Then the command-line confirms pipeline command bundle-pack

  Scenario: Command-line portable bundle unpack restores project setups from a chipz archive
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a packed portable chipz archive exists on disk
    When I run pipeline command bundle-unpack via the command-line
    Then the command-line confirms pipeline command bundle-unpack
