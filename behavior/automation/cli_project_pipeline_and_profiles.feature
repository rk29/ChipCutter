@automation
Feature: Command-Line Project Authoring, Custom Machine and Post Profiles, and CAM Pipeline Verification
  As a CNC Machinist
  I want to manage projects, shared keep-outs, custom machine and post profiles, and CAM pipeline verification commands from the command-line
  So that automated CAM workflows and shop profile management produce verifiable terminal and JSON outputs

  Scenario: Command-line project new creates a pure-2D project manifest
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I create a pure-2D project via the command-line
    Then the command-line project JSON reports pure-2D mode enabled

  Scenario: Command-line project set-properties persists material updates
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I update the project material to aluminum-6061-t6 via the command-line
    Then the command-line project JSON reports material aluminum-6061-t6

  Scenario: Command-line project save writes a canonical schema-version-1 manifest
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run canonical project save via the command-line
    Then the command-line save JSON reports schema version at least 1

  Scenario: Command-line machine swap dry-run previews changes in human-readable format
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I preview a command-line machine swap in dry-run mode
    Then the command-line dry-run prints human preview output

  Scenario: Command-line machine swap applies target machine generic
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I apply a command-line machine swap to generic
    Then the command-line swap JSON reports target machine generic

  Scenario: Command-line shared keep-out add authors a named region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I author a shared box keep-out region via the command-line
    Then the reloaded project contains the shared box keep-out region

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
    When I apply the shared box keep-out region to setup 0 via the command-line
    Then the command-line keep-out JSON confirms setup application

  Scenario: Command-line shared keep-out remove deletes an existing region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a shared box keep-out region exists in the project
    When I remove the shared box keep-out region via the command-line
    Then the shared box keep-out region is absent from the reloaded project

  Scenario Outline: Command-line custom <domain> profile clone creates an editable profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I clone a custom <domain> profile via the command-line
    Then the custom <domain> profile is listed in the catalog

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile edit updates profile settings
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom <domain> profile has been cloned via the command-line
    When I edit the custom <domain> profile via the command-line
    Then the command-line <domain> profile JSON reports action edit

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile export writes a profile file to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom <domain> profile has been cloned via the command-line
    When I export the custom <domain> profile via the command-line
    Then the exported <domain> profile file exists on disk

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile delete removes an existing custom profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom <domain> profile has been cloned via the command-line
    When I delete the custom <domain> profile via the command-line
    Then the custom <domain> profile is absent from the catalog

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line custom <domain> profile import installs an exported profile file
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an exported custom <domain> profile file exists on disk
    When I import the custom <domain> profile file via the command-line
    Then the custom <domain> profile is listed in the catalog

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line built-in <domain> profile rejects direct edits
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to edit a built-in <domain> profile via the command-line
    Then the command-line mutation on the built-in <domain> profile exits non-zero

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line built-in <domain> profile rejects deletion
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to delete a built-in <domain> profile via the command-line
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
    When I run strict advisor check on the operation via the command-line
    Then the strict command-line advisor check exits non-zero

  Scenario: Command-line machinability advisor auto-fix applies corrective overrides
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation has aggressive cutting parameters
    When I run advisor auto-fix on the project via the command-line
    Then the command-line advisor fix JSON reports at least 1 applied fix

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
    When I run strict standalone G-code verification on a program with a rapid plunge crash via the command-line
    Then the strict command-line G-code verification exits non-zero with a human-readable collision report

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
    When I run command-line project validation
    Then the command-line validation exits non-zero with error diagnostics

  Scenario: Command-line project validation rejects an aggressive cut under strict physics
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation has aggressive cutting parameters
    When I run strict-physics command-line project validation
    Then the command-line validation exits non-zero with error diagnostics

  Scenario: Command-line tri-dexel stock simulation reports ray probes, smooth preview, and surface finish metrology
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line tri-dexel stock simulation with metrology reports
    Then the command-line tri-dexel simulation reports hit ray probes
    And the command-line tri-dexel simulation reports smooth preview metrics
    And the command-line tri-dexel simulation reports surface finish metrics
    And the command-line simulation exports a final stock STL

  Scenario: Command-line heightmap stock simulation reports ray probes and smooth preview metrics
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line heightmap stock simulation with ray probes
    Then the command-line heightmap simulation reports hit ray probes
    And the command-line heightmap simulation reports smooth preview metrics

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
    When I pack the project into a portable chipz archive via the command-line
    Then the portable chipz archive exists on disk

  Scenario: Command-line portable bundle unpack restores project setups from a chipz archive
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a packed portable chipz archive exists on disk
    When I unpack the portable chipz archive via the command-line
    Then the unpacked project reloads with matching setup count
