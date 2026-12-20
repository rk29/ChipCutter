@automation
Feature: Command-Line Project Authoring, Custom Machine and Post Profiles, and CAM Pipeline Verification
  As a CNC Machinist
  I want to manage projects, shared keep-outs, custom machine and post profiles, and CAM pipeline verification commands from the command-line
  So that automated CAM workflows and shop profile management produce verifiable terminal and JSON outputs

  Scenario: Command-line project creation, property updates, and canonical save persist project metadata
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I create a pure-2D project, update project properties, and run canonical save via the command-line
    Then the command-line project JSON reports pure_2d true, material aluminum-6061-t6, and schema version at least 1

  Scenario: Command-line machine swap previews changes in dry-run mode and applies target machine
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I preview and apply a command-line machine swap on the project
    Then the command-line dry-run prints human preview output and live swap JSON reports target machine generic

  Scenario: Command-line shared keep-out regions support authoring, setup application, and removal
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I author, apply to setup, and remove a shared keep-out region via the command-line
    Then the command-line keep-out JSON confirms the created keep-out ID, setup application, and removed ID

  Scenario Outline: Command-line custom <domain> profiles clone, edit, export, delete, and import
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I clone, edit, and round-trip a custom <domain> profile via the command-line
    Then the command-line <domain> profile JSON reports clone, edit, export, delete, and import actions

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario Outline: Command-line built-in <domain> profiles reject edits and deletion
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to edit and delete a built-in <domain> profile via the command-line
    Then both command-line mutations on the built-in <domain> profile exit non-zero with error messages

    Examples:
      | domain             |
      | post-processor     |
      | machine-definition |

  Scenario: Command-line filtered toolpath generation exports a schema-version-1 CL-data bundle
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run filtered command-line toolpath generation with CL-data export
    Then the command-line generate JSON reports passed true and writes a schema version 1 CL-data bundle

  Scenario: Command-line CAD inspection reports STEP, STL mesh, and SVG vector metadata
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    When I inspect STEP, STL mesh, and SVG files via the command-line
    Then the command-line inspect JSON reports kinds step, mesh, and vector_2d

  Scenario: Command-line machinability advisor flags aggressive cuts in strict mode and auto-fixes them
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run strict advisor check and auto-fix on an aggressive operation via the command-line
    Then strict advisor check exits non-zero and advisor fix JSON reports at least 1 applied fix

  Scenario: Command-line cutter reach analysis reports tool diameter and setup metadata
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line reach analysis for an operation and an oversized short tool
    Then the command-line reach JSON reports a positive tool diameter and setup ID

  Scenario: Command-line standalone G-code verification checks stock bounds, cylindrical stock, and tool overrides
    Given a through-hole-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run standalone G-code verification across box bounds, cylindrical stock, and tool overrides via the command-line
    Then the command-line verification reports passed true across stock shapes and exports a final stock STL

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
    Then the command-line validation outputs report Validation PASSED and a JSON physics summary

  Scenario: Command-line project validation rejects dangling tool references and strict physics violations
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I validate a project with a missing tool and an aggressive strict-physics cut via the command-line
    Then both command-line validation checks exit non-zero with error diagnostics

  Scenario: Command-line stock simulation reports ray probes, smooth preview, and surface finish metrology
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line tri-dexel and heightmap simulations with ray probes and surface finish
    Then the command-line simulation reports hit ray probes, smooth preview metrics, and an exported stock STL

  Scenario: Command-line cumulative carryover build exports G-code summaries for multi-setup projects
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I build multi-setup carryover G-code via the command-line
    Then the command-line build prints Build SUCCEEDED and writes a build summary with at least 2 files

  Scenario: Command-line associative STEP reload rebinds setups in place
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run in-place associative STEP reload via the command-line
    Then the command-line reload output prints Associative STEP Reload and JSON passed true

  Scenario: Command-line portable bundle pack and unpack preserve project setups
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I pack and unpack a portable chipz archive via the command-line
    Then the unpacked project reloads with matching setup count and non-empty archive confirmation
